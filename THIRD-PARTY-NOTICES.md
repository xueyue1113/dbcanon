# 第三方声明

本仓库以 MIT 许可证发布（见 LICENSE）。以下说明设计参考与依赖的许可证边界。

## DBX

- 项目：[t8y2/dbx](https://github.com/t8y2/dbx)
- 许可证：Apache License 2.0（见 DBX 仓库的 LICENSE 与 NOTICE）

gov 在以下方面参考了 DBX 的公开设计与契约，**未复制其源文件**：

- 分层原则：单一核心（core）、独立驱动（driver）、单向依赖；
- 连接目录的字段模型（按类型生成表单、默认端口、保存密码开关、只读默认）；
- 凭据存储方式：数据库密码用 AES-256-GCM 信封加密，主密钥存放在操作系统凭据库（Windows Credential Manager 等），明文只在内存中短暂存在。

gov 的凭据实现（`crates/gov-desktop/src/secrets.rs`、`crates/gov-desktop/src/connections.rs`）是按上述方式独立编写的，未包含 DBX 的源代码，因此不构成对 DBX 代码的分发。

若今后直接复制或改写 DBX 的源文件，必须同时满足 Apache-2.0 第 4 条：保留版权与许可证声明、在修改过的文件中标注修改、并随分发附带 Apache-2.0 许可证文本与本声明。

DBX 的 NOTICE 记载了其 PL/SQL 调试相关贡献（来自 OceanBase ODC，Apache-2.0）。gov 未使用该部分代码。

## Rust 与前端依赖

依赖的许可证由各自 crate / npm 包声明，常见为 MIT 或 MIT OR Apache-2.0。发布二进制或再分发时，请自行核对其许可证与归属要求；建议在 CI 中加入许可证审计（例如 `cargo deny check licenses`）。

## 数据与内容

本仓库不包含任何客户数据、真实库结构、字段注释、快照、连接信息或凭据。示例夹具 `fixtures/messy-demo/` 为完全虚构的合成数据。