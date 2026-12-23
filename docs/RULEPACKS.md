# 社区规则包编写与贡献指南

`dbcanon` 支持以 **Policy-as-Code（声明式 YAML 规则包）** 的方式定义并复用数据治理规范。团队可以将表注释、字段注释、负责人归属、安全分级、临时表命名等要求固化在仓库中，通过 `dbcanon policy check-rules` 在本地或 CI 流水线中自动执行门禁检查。

开箱即用示例见：[examples/rulepacks/dw-standard.yaml](../examples/rulepacks/dw-standard.yaml)。

## 规则包文件结构

每个规则包是一个合法的 YAML 文件（注意：为兼容仓库零注释规范，社区规则包中**不要编写 `#` 注释**，说明信息请写入 `description` 字段）。

### 顶层字段

| 字段 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `version` | string | 是 | 规则包格式版本，当前固定为 `"1"` |
| `name` | string | 是 | 规则包唯一名称（建议使用小写字母与连字符，如 `dw-standard`） |
| `description` | string | 是 | 规则包适用场景与治理目标说明 |
| `rules` | array | 是 | 规则条目列表，至少包含一条规则 |

### 单条规则字段（`rules[]`）

| 字段 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `id` | string | 是 | 规则唯一标识，建议带领域前缀（如 `dw-table-owner-required`） |
| `title` | string | 否 | 规则简短标题 |
| `description` | string | 否 | 规则判定意图与修复建议 |
| `severity` | string | 是 | 严重级别：`warning` 或 `error` |
| `target` | string | 是 | 检查对象：`table` 或 `column` |
| `require_comment` | bool | 否 | 要求目标对象必须存在非空注释 |
| `require_owner` | bool | 否 | 要求表必须指定负责人 |
| `require_security_level` | bool | 否 | 要求表必须标注安全等级 |
| `forbid_contains` | string | 否 | 禁止对象名称包含指定子串（如 `"_tmp"`） |

## 内置示例规则包：`dw-standard.yaml`

| 规则 ID | 级别 | 对象 | 校验条件 |
| --- | --- | --- | --- |
| `dw-table-comment-required` | `warning` | `table` | `require_comment: true` |
| `dw-column-comment-required` | `warning` | `column` | `require_comment: true` |
| `dw-table-owner-required` | `error` | `table` | `require_owner: true` |
| `dw-table-security-level` | `warning` | `table` | `require_security_level: true` |
| `dw-no-temp-table` | `error` | `table` | `forbid_contains: "_tmp"` |

## CLI 使用方式

使用 `dbcanon policy check-rules` 执行规则包校验：

```bash
dbcanon policy check-rules --rules examples/rulepacks/dw-standard.yaml
```

常用参数说明：

| 参数 | 说明 |
| --- | --- |
| `--rules <PATH>` | 指定 YAML 规则包文件路径 |
| `--strict` | 严格模式：存在 `warning` 级别违例时也以非零状态码退出 |
| `--json` | 输出结构化 JSON 结果，便于程序解析或归档 |
| `--markdown` | 输出 Markdown 汇总报告，适合直接回帖至 PR 评论 |

示例：

```bash
dbcanon policy check-rules --rules examples/rulepacks/dw-standard.yaml --strict
dbcanon policy check-rules --rules examples/rulepacks/dw-standard.yaml --json
dbcanon policy check-rules --rules examples/rulepacks/dw-standard.yaml --markdown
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
          dbcanon policy check-rules \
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
