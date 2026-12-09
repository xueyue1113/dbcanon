# dbcanon-driver-doris

Apache Doris 只读驱动。复用 MySQL 线协议（SQLx `mysql` + Tokio + rustls），元数据、例程、
表和字段特征、只读查询都在本 crate 内实现，不进入 dbcanon-core。

依赖边界：`dbcanon-driver`（trait）、`dbcanon-types`（DTO）、`dbcanon-sql`（Doris 方言只读校验），
以及自身数据库 SDK（SQLx）。不依赖 dbcanon-core，不依赖 CLI 或桌面层。

## 公开接口

- `DorisDriverFactory`：唯一注册入口，实现 `DriverFactory`。
- `DorisDriver`：实现 `Driver`，六个方法均为真实实现，没有占位分支。
- `DorisConnectSettings`：连接参数解析结果，密码不进 `Debug`、不进 `describe()`。
- `kind()`、`driver_info()`：驱动身份。
- `DorisSslMode`、`DORIS_FE_PORT`、`PASSWORD_ENV`、`SSL_MODE_ENV`：连接期常量与枚举。
- `quote_identifier`、`qualified`、`string_literal`：标识符与字面量引用，供调用方或测试复用。

## 连接参数与驱动分派

| 来源 | 用途 |
| --- | --- |
| `ConnectionConfig.db_type` | 必填，必须为 `doris`；驱动分派只读取该字段 |
| `ConnectionConfig.host` | FE 主机，必填 |
| `ConnectionConfig.port` | FE MySQL 协议端口；未给时回落到 `DORIS_FE_PORT`（9030） |
| `ConnectionConfig.database` | 当前库，必填，元数据全部按它过滤 |
| `ConnectionConfig.username` | 必填 |
| `DBCANON_DORIS_PASSWORD` | 密码唯一来源，未设置时 `create` 直接返回 `InvalidInput` |
| `DBCANON_DORIS_SSL_MODE` | 可选，`disabled` / `preferred`（默认）/ `required` / `verify_ca` / `verify_identity` |

密码不写入代码、不写入项目文件、不拼进连接串；SQLx 使用 `MySqlConnectOptions` 逐字段赋值，
错误文本输出前再对密码做一次替换。

端口与分派规则：

- 驱动分派按 `db_type` 精确匹配，端口、连接名、主机名都不参与数据库类型判定。
- `port` 显式给出时按原值使用，3306、33060、9030 或任意 1 到 65535 的端口都接受。
- 只有 `port` 为空时才回落到 9030。
- 端口 0 不是可达端点，直接拒绝。
- 缺少 `host`、`database` 或 `username` 时拒绝创建 Doris 驱动，不回退到其他数据库类型。

## CLI 集成

`dbcanon-cli` 用可选 feature 接入本驱动，默认构建只有 SQLite，Doris 需要显式打开：

```bash
cargo build -p dbcanon-cli --no-default-features --features doris
cargo build -p dbcanon-cli --features doris
```

### drivers

`dbcanon-cli` 在 `doris` feature 打开时通过唯一 `dbcanon-drivers` 注册表注册 `DorisDriverFactory`，
`dbcanon drivers` 因此多出一行 `doris: ...`；没有该 feature 时列表里不会出现 `doris`。
注册表按 `db_type` 精确分派，注册顺序不影响结果；空的 `dbcanon-driver-mysql` 壳不会注册。

### scan

`dbcanon scan` 的远端参数原样写入 `ConnectionConfig` 再交给工厂：

| CLI 参数 | `ConnectionConfig` 字段 | 说明 |
| --- | --- | --- |
| `--driver` | `db_type` | 远端目标必须显式写 `--driver doris` |
| `--host` | `host` | FE 主机，Doris 必填 |
| `--port` | `port` | FE MySQL 协议端口；省略时回落到 9030 |
| `--username` | `username` | 用户名，Doris 必填 |
| `--name` | `name` | 连接名，缺省 `cli-scan`；不参与类型判定 |
| `--database` 或位置参数 | `database` | 当前库；`--database` 优先于位置参数 |

```bash
dbcanon scan sales --driver doris --host fe.internal --port 9030 --username reader --name doris-warehouse
dbcanon scan sales --driver doris --host fe.internal --username reader --name doris-warehouse --format text
```

- 密码只来自 `DBCANON_DORIS_PASSWORD`，CLI 不提供密码参数，也不会把密码写进项目文件或连接串。
- 只有不带 `--host`、`--port`、`--username` 且不给 `--database` 的旧位置参数路径才按 SQLite 处理。
- 远端目标要同时给 `--driver doris`、`--host` 和库名；缺任一项 Doris 工厂就不认领，扫描会以“没有注册驱动支持该目标”结束。
- `--port` 给 3306 或 33060 时仍按显式端口使用，不会被误判为 MySQL，也不会被类型逻辑拒绝。

## 方法行为

### test

`SELECT VERSION()` 单条轻量查询，返回 FE 版本与 `host:port/database`。空值视为失败而不是成功。

### catalog

- 表/视图：`information_schema.tables`，按 `TABLE_SCHEMA` 等值过滤当前库，`ORDER BY TABLE_NAME`。
- 字段：`information_schema.columns`，读取 `COLUMN_NAME`、`DATA_TYPE`、`IS_NULLABLE`、`COLUMN_COMMENT`，
  按 `TABLE_NAME, ORDINAL_POSITION` 排序后按表归并。
- Rust 侧再按表名稳定排序，保证两次扫描顺序一致。
- `TABLE_TYPE` 归一为 `table` / `view`。
- 全过程不出现 `SELECT *`，不读取任何业务行。
- 表列表为空时再查 `information_schema.schemata` 确认库是否存在；不存在则明确报错，不静默返回空目录。
- 未读取 `COLUMN_TYPE`：老版本 Doris 该列不稳定，`DATA_TYPE` 已是稳定可用的类型名。

### routines

- 优先读 `information_schema.views.VIEW_DEFINITION`，按 `TABLE_NAME` 排序。
- 定义为空时单视图回退 `SHOW CREATE VIEW`（固定只读语句，非用户输入，不经 SQL 校验器）。
- 仍拿不到定义时填 `unavailable_reason`，不编造 SQL。
- `information_schema.views` 整体不可读时返回一条 `kind = "unavailable"` 的占位记录并写明原因，
  让调用方看到“没读到”，而不是看到“没有视图”。
- Doris 无存储过程，因此不返回过程条目；这是能力边界，不是解析失败。

### profile

- 先用 `information_schema.tables` 确认表存在，再用 `information_schema.columns` 建立列白名单。
- 表名、列名必须命中白名单后才用反引号引用；库名、表名、列名都经过引用函数校验。
- 先 `SELECT COUNT(*)` 取总行数，再逐列执行
  `SELECT COUNT(c), COUNT(DISTINCT c), CAST(MIN(c) AS STRING), CAST(MAX(c) AS STRING) FROM db.tbl`。
- 类型不可排序（`array`、`map`、`struct`、`json`、`bitmap`、`hll` 等）时降级为
  `SELECT COUNT(c), COUNT(DISTINCT c) FROM db.tbl`；再次失败则记入 `unavailable_reason`。
- 只返回聚合值，不把整表拉进内存；`masked_common_values` 始终为空，不读取原始行。
- `MIN`/`MAX` 文本按 128 字符截断，避免把长文本原值带出。
- 总行数为 0 时 `null_ratio` 记 0.0。

### execute_readonly

1. 先过 `dbcanon_sql::check_readonly_sql(sql, SqlDialect::Doris)`：单语句、仅 SELECT、拒绝写、DDL、`CALL`、
   `EXPLAIN`、`SET`、危险函数与锁子句。
2. 再检查首关键字为 `select` / `with` / `(`，双重防线。
3. 通过后才建立连接并用文本协议流式取行。
4. `max_rows` 达到上限即停止并置 `truncated`；累计字节超过 `max_result_bytes` 同样停止并置 `truncated`；
   `timeout_seconds` 由 Tokio 超时兜底，超时报错而不是返回半份数据。
5. 每行按文本解码；二进制值显示为 `<binary:N bytes>`，不转义、不猜编码。

Doris 没有 MySQL 的 `SET SESSION TRANSACTION READ ONLY`，驱动不发送任何会话写语句；
调用方如需更强隔离，应给扫描账号授予只读权限。

## 已知限制

- 使用文本协议（`sqlx::raw_sql`），不依赖 Doris 对二进制预处理语句的支持；代价是结果集为空时
  无法从协议里拿到列名，此时 `QueryResult.columns` 为空，`rows` 也为空。
- 元数据单次读取上限 500000 行、30 秒；超限直接报错，不静默截断目录。
- 外部 catalog（hive / jdbc 等）同名 schema 的元数据可能被 `TABLE_SCHEMA` 等值过滤一并命中，
  首版不做 catalog 维度过滤。
- 数据库名大小写按 Doris 语义精确匹配；大小写不一致时不会命中，会由 schemata 检查报出“库不存在”。

## 测试

- 单元测试：标识符引用、字符串字面量转义、每条 SQL 的构造结果、按 `db_type` 分派、显式 3306 端口、
  密码错误路径、profile 计数解析、写入 SQL 在连接前被拒绝。全部不联网。
- 远程验收测试标记为 live tests，位于 `tests/live_doris.rs`，全部 `#[ignore]`，需要设置
  `DBCANON_DORIS_HOST`、`DBCANON_DORIS_PORT`、`DBCANON_DORIS_DATABASE`、`DBCANON_DORIS_USERNAME`、`DBCANON_DORIS_PASSWORD`，
  只读取元数据和聚合值：

```bash
cargo test -p dbcanon-driver-doris -- --ignored
```
