# Codex Review Sweep — 2026-02-25

9 comments across 7 PRs. 6 fixed, 3 declined.

## Fixed

| PR | Issue | Fix | Regression Test |
|----|-------|-----|-----------------|
| [#10](https://github.com/justin252/penny/pull/10) | FK enforcement disabled (P1) | Added `PRAGMA foreign_keys = ON` to `init_db` | `foreign_keys_enforced` — inserts invalid FK, asserts error |
| [#11](https://github.com/justin252/penny/pull/11) | Empty category segments accepted (P1) | Validate path + each segment non-empty after trim | `rejects_empty_path`, `rejects_empty_segment`, `rejects_whitespace_only` |
| [#13](https://github.com/justin252/penny/pull/13) | Wildcard delimiter finds wrong position (P2) | Replaced `find(delim)` with `strip_prefix` — subcategory is everything after matched prefix | `wildcard_prefix_contains_delimiter` — `Foo-Bar-*` with `-` delimiter |
| [#14](https://github.com/justin252/penny/pull/14) | Uncategorized count inflated by skipped dupes (P2) | Moved `uncategorized += 1` inside `if inserted` block | `import_dedup_does_not_inflate_uncategorized` |
| [#16](https://github.com/justin252/penny/pull/16) | `CAST(amount AS REAL)` loses precision (P2) | Replaced SQL SUM with Rust-side `Decimal` aggregation (balance + spending) | `balance_exact_decimal_precision` — verifies `0.10 + 0.20 == 0.30` |
| [#16](https://github.com/justin252/penny/pull/16) | No thousands separators in balance (P3) | Added comma grouping to `format_balance` + `format_amount` in spending | N/A (display-only) |

## Declined

| PR | Issue | Reason |
|----|-------|--------|
| [#12](https://github.com/justin252/penny/pull/12) | Config override drops built-in category_mapping (P2) | By design — config format is a complete schema replacement, not a merge. Users who want built-in mappings use the built-in format + config rules. |
| [#14](https://github.com/justin252/penny/pull/14) | Dry-run doesn't account for dedup (P2) | Intentional — dry-run skips DB, can't know existing hashes. Count reflects CSV contents, not net-new rows. |
| [#15](https://github.com/justin252/penny/pull/15) | COALESCE collision with real "Uncategorized" category (P2) | Theoretical — we control all category creation, nothing produces a category named "Uncategorized". Display label, not a category path. |

## Stats

- Tests: 68 → 75 (+7 regression tests)
- All fixes on branch `feat/m0-step12-polish` (not yet committed)
