# 架构守卫规则

首版实现 cargo metadata 检查，至少拦截：

1. gov-types 依赖任何上层 crate 或数据库 SDK。
2. gov-sql 依赖 gov-core、gov-driver 或项目存储。
3. gov-driver 引入任何具体数据库 SDK。
4. gov-core 直接依赖 rusqlite、SQLx 或 MySQL / Doris SDK。
5. 具体驱动依赖 gov-core。
6. gov-desktop 或 gov-cli 出现扫描、概念合并、指标抽取实现。
7. 默认 feature 意外包含 MySQL、Doris 或模型依赖。

8. Rust、SQL、TypeScript、Vue、CSS 和配置代码出现注释。

检查未实现前，不把目录分层描述成“架构已经自动验证”。


## 零注释检查

在仓库根目录使用 Node.js 内置模块运行，不需要安装依赖：

```bash
node tests/architecture/no-comments.test.mjs
```

脚本递归扫描 Rust、SQL、TypeScript、Vue、CSS、TOML、JSON、YAML、HTML 等代码文件，跳过 .git、target、node_modules、dist、build、out、coverage、.vite 等目录和常见生成物。它会忽略字符串、模板字符串、SQL 字符串和正则表达式中的伪注释；发现注释时按文件和行号输出并 exit 1，全部干净时 exit 0。

crates/gov-driver-doris/** 和 crates/gov-sql/src/extract.rs 由并行 agent 负责清理；主 agent 在合并后运行全量检查。