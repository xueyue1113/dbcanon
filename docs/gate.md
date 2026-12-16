# Governance Gate

`dbcanon gate <project-dir>` evaluates a small, explicit set of governance rules
against a scanned project and exits non-zero when any enabled rule fails. It is
meant for CI and release scripts: a dictionary can be generated without passing
the gate, but a delivery pipeline should stop on a failing gate.

Nothing is written to the source database. The gate reads the saved snapshot,
the registry and `annotations.yaml`, so human notes and accepted AI drafts count
as documented comments.

## Rules

| Rule id | Meaning | Default |
|---|---|---|
| `column_comment_coverage` | documented columns / all columns, percent | `>= 60.0%` |
| `missing_columns` | columns with an empty comment | disabled |
| `missing_tables` | tables and views with an empty table comment | disabled |
| `conflicts` | issues whose status is `conflict` | `<= 0` |
| `open_issues` | issues without an `issue_resolution` record | disabled |
| `semantic_mismatch` | open `semantic_mismatch` issues written by the semantic value check | `<= 0` |
| `snapshot_freshness` | age of the last scan in days | `<= 7` |

An unknown scan time fails `snapshot_freshness` rather than silently passing.

`semantic_mismatch` counts semantic-check findings whose field comment declarations
disagree with sampled values and that have no human resolution in `registry.yaml`.
To fix: open the semantic value check (取值核对), review each mismatch and mark it
已核对，无问题 or 忽略, or fix the column comment/data and rerun the check.
Reviewed and ignored decisions are saved in the registry and exported to `traps.md`
so AI tools can read the verified findings without seeing ignored non-issues.

## Thresholds

Put a `gate.json` in the project root to commit team thresholds; CLI flags
override individual values without editing the file.

```json
{
  "min_column_coverage_pct": 80.0,
  "max_missing_columns": 20,
  "max_conflicts": 0,
  "max_issues": 5,
  "max_semantic_mismatches": 0,
  "max_stale_days": 14
}
```

Omitted fields keep their defaults. Setting a rule to `null` disables it
(`--max-*` flags turn an individual cap back on for one run).

## CLI

```bash
dbcanon gate ./my-project
dbcanon gate ./my-project --min-column-coverage 85 --max-missing-columns 10
dbcanon gate ./my-project --max-semantic-mismatches 0
dbcanon gate ./my-project --config ./ci/gate.json --json
```

Exit code `0` means every enabled rule passed; non-zero means at least one rule
failed and stderr lists each failed rule with its actual and required value.
`--json` prints the full report (metrics, checks, thresholds) for CI artefacts.

## Desktop

The overview page shows the same verdict from `<project>/gate.json` with the
default thresholds: pass/fail, comment coverage and each failed rule.

## Relationship to the ledger

Every patrol archive entry stores a snapshot of the same metrics
(`tables`, `views`, `columns`, `documented_columns`, `comment_coverage_pct`,
`missing_columns`, `missing_tables`, `missing_views`, `conflicts`,
`open_issues`). The desktop overview plots the recent entries as a coverage
trend so a team can see whether the gate is getting closer or drifting.
Entries written before metrics existed fall back to computing coverage from the
archived snapshot and mark `conflicts` / `open_issues` as unknown.
