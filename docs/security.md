# Security Design Rationale

Executable security checks live in `crates/dbcanon-sql/src/safety.rs`, `tests/architecture/dependency-check.mjs`, and `tests/architecture/invariants-check.mjs`.

## Why `LIMIT` / `FETCH` Is Rejected Inside Subqueries

`check_readonly_sql` intentionally rejects `LIMIT` and `FETCH` in derived tables, `IN (SELECT ...)` subqueries, and CTE bodies so row capping stays on a single predictable outer surface bounded by driver `max_rows`, byte, and timeout limits, avoiding dialect divergence (`TOP` vs `FETCH` vs `LIMIT`).

To cap rows per group inside a subquery, rank with a window function and filter outside:

```sql
SELECT *
FROM (
  SELECT t.*, ROW_NUMBER() OVER (PARTITION BY k ORDER BY ts DESC) AS rn
  FROM t
) x
WHERE rn <= 5
LIMIT 100
```
