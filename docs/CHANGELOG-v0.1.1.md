# dbcanon v0.1.1

> 发布方式：Git Tag `v0.1.1`（本地与 GitHub 开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心跃升

1. **血缘信噪比跃迁（真实多方言 ETL 压测）**：
   - 同文件共声明多源写入不再误报 `conflict`，实测 201 条生产级 SQL 任务 **`conflict` 降低 93%**（仅保留真实跨文件口径分歧），总警告下降 **88.5%**。
   - 唯一已知来源消歧（`ambiguous_column` 清零）、缺分号顶层多语句恢复（`unparsed_statement` 清零）、跨表多语句往返回填降级为 `Info` 级 `staging_roundtrip`（`invalid_direction` 清零），新增恢复 128 条真实血缘边。
2. **「AI 找人来治理」MCP 闭环底座（`.dbcanon/ai-requests/`）**：
   - 新增 `request_human_review` 与 `list_ai_requests` 两个零凭据 MCP 工具（常驻工具 **13 → 16 个**）。
   - AI 遇到缺含义、指标冲突、字段不规范、模糊血缘或敏感定级时主动写入去重工单（累加 `hit_count` 与 `last_seen_at`），人类裁决后下次调用立得权威结论。
3. **字段规范化检查引擎（`field_standards` + MCP）**：
   - 新增 6 规则零侵入体检（`non_snake_case`、`time_suffix_mismatch`、`boolean_prefix_missing`、`missing_comment`、`id_code_type_drift`、`synonym_naming_drift` 内置 10 组同义字段簇）及 `audit_field_standards` MCP 工具。
4. **跨平台打包与社区共建工程化**：
   - 修复 `scripts/package-app.sh` 在 Windows MSYS2 下写 `latest.json` 的路径转换 `ENOENT` 问题。
   - 完善 `CODE_OF_CONDUCT.md`、`.github/ISSUE_TEMPLATE/`（新增数据源与规则包提案模板）及 `.github/PULL_REQUEST_TEMPLATE.md`。
   - 新增 `docs/VISION-AND-TRUST.md` 战略与信任飞轮文档。
