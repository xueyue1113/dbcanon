# Git-Native 多人协作最佳实践

`dbcanon` 采用本地只读、Git 原生的治理工作流，适合通过 Pull Request 进行口径与脱敏评审。

## 推荐协作流程

1. 团队成员各自连接只读库执行扫描与补全注释。
2. 在数据总览页使用负责人筛选（全部负责人 / 未认领 / 指定成员）认领名下核心表。
3. 在表详情中修改业务口径、密级（L1–L4）与脱敏策略（`redact` / `partial` / `auto` / `none`）。
4. 使用总览页「复制 PR 摘要」按钮生成 Markdown 治理快照，粘贴到 PR 描述中供评审。
5. 通过 CI 接入 `.github/workflows/dbcanon-gate-reusable.yml` 执行零注释、i18n 与前端不变量门禁。

## 冲突处理原则

- 同一字段存在口径或密级分歧时，在 PR Review 中以业务负责人确认为准。
- 禁止直接提交明文数据库密码、API Key 或真实样本明细。
