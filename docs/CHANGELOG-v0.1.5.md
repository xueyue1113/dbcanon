# dbcanon v0.1.5（草案）

> 发布方式：Git Tag `v0.1.5`（本地与 GitHub 开源版草案） · 协议：Apache-2.0 + `NOTICE` 强制署名 · 说明：继续在 `0.1.x` 版本线迭代。

## 核心跃升

1. **Policy-as-Code 自定义规则引擎**：
   - 支持以声明式 YAML 规则包定义表与字段治理规范（注释完整性、负责人归属、安全等级标注、命名黑名单子串拦截等），区分 `warning` 与 `error` 严重级别。
2. **CLI 规则门禁命令 `dbcanon policy check-rules`**：
   - 新增 `--rules` 指定规则包文件、`--strict` 严格模式（警告即失败）、`--json` 结构化输出与 `--markdown` PR 摘要输出，方便直接接入 CI/CD 流水线。
3. **社区示例规则包与文档体系**：
   - 新增开箱即用的数仓通用治理规则包 [examples/rulepacks/dw-standard.yaml](../examples/rulepacks/dw-standard.yaml)（5 条高频治理规则：表注释、字段注释、表负责人、表安全等级、临时表 `_tmp` 拦截）。
   - 新增社区规则包编写与贡献指南 [docs/RULEPACKS.md](RULEPACKS.md)，覆盖 YAML 字段说明、CLI 参数、CI 集成片段及 `.github/ISSUE_TEMPLATE/rulepack_proposal.yml` 提交流程。
4. **发布流水线与验证优化**：
   - 优化 `.github/workflows/release.yml`：为 `Build CLI` 与 `Build Desktop` 的 `macos-latest` 目标启用 `continue-on-error`，并将 `publish` 条件调整为 `startsWith(github.ref, 'refs/tags/v') && !cancelled()`，实现非阻塞 macOS 发布。
   - 完成 `v0.1.4` 安装包本地验证，确保既有发行包与发布流程稳定可用。
