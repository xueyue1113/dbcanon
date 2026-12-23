# Changelog — v0.0.46

## 血缘导入与解析增强

- **容器文件 SQL 自动展开**（`crates/dbcanon-core/src/lineage/mod.rs`、`parse_files.rs`）：
  - 新增 `expand_input_files()`，将调度器 CSV/TSV 导出的 SQL 批次、JSON/JSONL/dbt `manifest.json` 工作流、Markdown 围栏 SQL 代码块展开为确定性虚拟 SQL 文件，普通业务 CSV 与散文文档保持原样，不复制行数据。
  - 支持 RFC 4180 多行引号单元格与转义双引号，自动识别任务名/SQL 列，并对非 SQL 任务生成清单说明。
  - 扩展输入类型识别：`.hql` / `.ddl` / `.dml`、`.json` / `.jsonl` / `.yaml` / `.yml` / `.log`；AI digest 限制前 40 个文件，`row_data=excluded` 不变。
- **血缘文件选择器升级**（`LineagePage.vue`、中英文 `i18n.ts`）：支持最多 50 个文件、单文件 10 MB，新增 CSV 列映射面板（自动 / SQL 批次 / 仅表头）与实时解析状态徽章。

## 界面与导出修复

- **新品牌图标与亮/暗色主题统一**（`brand.rs`、`dictionary.rs`、`dictionary_script.rs`、`dictionary_style.rs`、`html.rs`）：
  - 离线报告与数据字典使用统一方形品牌标识，支持跟随系统 `prefers-color-scheme` 与手动切换并持久化；报告新增「深色 / 浅色」切换按钮。
  - 修复深色主题下顶栏、面板与控件配色不一致的问题，统一 CSS 变量与品牌样式注入顺序。
- **交互细节**：血缘详情面板默认折叠并在选中节点/边/字段时自动展开；最近访问表上限提升至 20；修复业务说明保存提示文案时区参数与 toast 调用。

## 质量验证

- 架构检查（no-comments / invariants / dependency / frontend-invariants）、`cargo test --workspace`、`npm test`（174 项）与 `vue-tsc --noEmit` 全部通过。
