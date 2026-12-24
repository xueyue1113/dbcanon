# 社区规则包编写与贡献指南

`dbcanon` 支持以 **Policy-as-Code（声明式 YAML 规则包）** 的方式定义并复用数据治理规范。团队可以将表注释、字段注释、负责人归属、安全分级、临时表命名等要求固化在仓库中，通过 `dbcanon policy check-rules` 在本地或 CI 流水线中自动执行门禁检查。

开箱即用规则包见 `examples/rulepacks/` 目录。

## 规则包文件结构

每个规则包是一个合法的 YAML 文件（注意：为兼容仓库零注释规范，社区规则包中**不要编写 `#` 注释**，说明信息请写入 `description` 字段）。

### 顶层字段

| 字段 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `version` | string | 否 | 规则包格式版本，默认 `"1"` |
| `name` | string | 是 | 规则包唯一名称（建议使用小写字母与连字符，如 `dw-standard`） |
| `description` | string | 否 | 规则包适用场景与治理目标说明 |
| `rules` | array | 是 | 规则条目列表，至少包含一条规则 |

### 单条规则字段（`rules[]`）

| 字段 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `id` | string | 是 | 规则唯一标识，建议带领域前缀（如 `dw-table-owner-required`） |
| `name` | string | 是 | 规则简短名称 |
| `severity` | string | 否 | 严重级别：`info`、`warning`（默认）或 `error` |
| `target` | string | 是 | 检查对象：`table` 或 `column` |
| `name_prefix` | string | 否 | 要求对象名称以指定前缀开头 |
| `name_suffix` | string | 否 | 要求对象名称以指定后缀结尾 |
| `forbid_contains` | string[] | 否 | 禁止对象名称包含列表中的任一子串（如 `["_tmp", "_bak"]`） |
| `require_comment` | bool | 否 | 要求目标对象必须存在非空注释 |
| `require_owner` | bool | 否 | 要求表必须指定负责人 |
| `require_security_level` | bool | 否 | 要求表必须标注安全等级 |
| `message` | string | 否 | 违例提示信息 |
| `suggestion` | string | 否 | 修复建议 |

## 内置规则包预设

| 预设名 (`--preset`) | 文件 | 规则数 | 适用场景 |
| --- | --- | ---: | --- |
| `dw` | [examples/rulepacks/dw-standard.yaml](../examples/rulepacks/dw-standard.yaml) | 5 | 数仓通用治理基线（表/字段注释、负责人、安全等级、禁止 `_tmp`） |
| `finance` | [examples/rulepacks/finance-compliance.yaml](../examples/rulepacks/finance-compliance.yaml) | 6 | 金融合规审计（强制负责人、安全分级、表注释，禁止 `_tmp`/`_bak`/`_backup`/`_test`/`_dev`） |
| `ecommerce` | [examples/rulepacks/ecommerce-dw.yaml](../examples/rulepacks/ecommerce-dw.yaml) | 6 | 电商数仓建模（责任人、口径注释、安全等级，拦截 `_tmp`/`_test`/`_demo`/`_bak`/`_old`/`_copy`） |
| `pii` | [examples/rulepacks/pii-strict.yaml](../examples/rulepacks/pii-strict.yaml) | 6 | 严格隐私合规（全量 error 级负责人、分级、注释校验，阻断临时导出表与明文凭据字段） |

## CLI 使用方式

### 1. 初始化规则包：`dbcanon policy init-rules`

从内置预设生成可编辑的规则包文件：

```bash
dbcanon policy init-rules --preset dw --out .dbcanon/rules/dw-standard.yaml
dbcanon policy init-rules --preset finance --out .dbcanon/rules/finance-compliance.yaml
dbcanon policy init-rules --preset ecommerce --out .dbcanon/rules/ecommerce-dw.yaml
dbcanon policy init-rules --preset pii --out .dbcanon/rules/pii-strict.yaml
```

若目标文件已存在，默认拒绝覆盖；需要覆盖时显式传入 `--force`。

### 2. 校验规则包：`dbcanon policy check-rules`

```bash
dbcanon policy check-rules <PROJECT_DIR> --rules examples/rulepacks/dw-standard.yaml
```

常用参数说明：

| 参数 | 说明 |
| --- | --- |
| `--rules <PATH>` | 指定 YAML 规则包文件或目录（默认查找 `<project>/.dbcanon/rules` 或 `<project>/rules`） |
| `--strict` | 严格模式：存在 `warning` 级别违例时也以非零状态码退出 |
| `--json` | 输出结构化 JSON 结果，便于程序解析或归档 |
| `--markdown` | 输出 Markdown 汇总报告，适合直接回帖至 PR 评论 |

示例：

```bash
dbcanon policy check-rules ./my-project --rules examples/rulepacks/finance-compliance.yaml --strict
dbcanon policy check-rules ./my-project --rules examples/rulepacks/ecommerce-dw.yaml --json
dbcanon policy check-rules ./my-project --rules examples/rulepacks/pii-strict.yaml --markdown
```

### 3. 治理文件拆分与合并：`dbcanon policy split` / `merge`

多人协作维护 `governance.yaml` 时，可将其按表拆分为 `governance.d/index.yaml` 与 `governance.d/tables/*.yaml`，避免 Git 合并冲突：

```bash
dbcanon policy split <PROJECT_DIR>
dbcanon policy split <PROJECT_DIR> --out-dir governance.d --json
```

评审完成后，可将拆分目录合并回 `governance.yaml`：

```bash
dbcanon policy merge <PROJECT_DIR>
dbcanon policy merge <PROJECT_DIR> --dir governance.d --json
```

## CI 集成片段

可在 GitHub Actions 工作流中加入如下步骤，在 Pull Request 中自动执行数仓规则校验并生成 Markdown 报告：

```yaml
name: Governance Policy Check

on:
  pull_request:

jobs:
  check-rules:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Run dbcanon rulepack check
        run: |
          dbcanon policy check-rules ./my-project \
            --rules examples/rulepacks/dw-standard.yaml \
            --strict \
            --markdown
```

## 社区贡献流程

欢迎向社区提交面向电商、金融、医疗、SaaS 等场景的通用治理规则包或命名规范：

1. **先提提案**：通过 [.github/ISSUE_TEMPLATE/rulepack_proposal.yml](../.github/ISSUE_TEMPLATE/rulepack_proposal.yml) 提交 Rule Pack Proposal，说明行业场景、治理痛点及参考标准。
2. **仅使用脱敏/合成示例**：提交的规则说明与正反例必须 100% 为合成数据，严禁包含任何真实客户库表结构或敏感信息。
3. **遵循零注释与协议要求**：YAML 规则包中不要包含 `#` 注释；提交前运行 `node tests/architecture/no-comments.test.mjs` 确认通过，并确认贡献内容遵循 Apache-2.0 协议。
4. **发起 PR**：将规则包放置于 `examples/rulepacks/<pack-name>.yaml`，并在 PR 描述中附上 `dbcanon policy check-rules` 的验证结果。
