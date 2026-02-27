# M1: Multi-source Ingestion

> Status: draft
> Depends on: M0
> Blocks: S (API+UI), M5 (CC optimization), M8 (investing)

## Goal

Import from multiple banks/cards. Cross-source dedup flagging. Balance snapshots populated on import. `penny net-worth` shows total across all accounts.

## Schema changes

```sql
-- No new tables needed; M0 schema is sufficient.
-- balance_snapshots (exists, start populating on import)
-- accounts (exists, institution column already there)
```

### Balance snapshot population

On import:
1. If format provides a balance column (SoFi `Current balance`, BofA `Running Bal.`), use last row's balance as snapshot
2. Otherwise compute running sum from all transaction amounts for the account
3. Upsert into `balance_snapshots` with the latest transaction date
4. Manual override: `penny balance set <account> <amount>`

## Format schemas

### Design principle

**Format schemas are mechanical column mappers.** They tell the parser where to find date, amount, description, and optionally a category column and reference column. That's it. Category mappings on format schemas are optional convenience defaults – the real categorization flows through config rules in `config.toml` (already built in M0, composable across all formats).

A user who adds a new bank shouldn't need to write Rust. They add a `[[formats]]` section to config.toml:

```toml
[[formats]]
name = "my-bank"
date_column = "Trans Date"
amount_column = "Amount"
description_column = "Memo"
date_format = "%m/%d/%Y"
amount_sign = "standard"
```

Built-in schemas are just pre-configured versions of this for common banks.

### Built-in formats

**Amex Gold** (existing)
- Headers: `Date,Description,Amount,...,Reference,Category`
- `date_format = "%m/%d/%Y"`, `amount_sign = "flip"` (positive = expense)
- Category column: `Category` (bank-provided, optional)
- Reference column: `Reference` (strong dedup)

**SoFi Savings** (new)
- Headers: `Date,Description,Type,Amount,Current balance,Status`
- `date_format = "%Y-%m-%d"`, `amount_sign = "standard"`
- Category column: `Type` (DIRECT_DEPOSIT, WITHDRAWAL, etc.)
- Balance column: `Current balance` → use for snapshots

**BofA Checking** (new)
- Headers: `Date,Description,Amount,Running Bal.`
- `date_format = "%m/%d/%Y"`, `amount_sign = "standard"`
- **Preamble**: 6 summary rows before real header. Parser skips to header row.
- Balance column: `Running Bal.` → use for snapshots
- No category column

**Capital One Venture X** (new)
- Headers: `Transaction Date,Posted Date,Card No.,Description,Category,Debit,Credit`
- `date_format = "%Y-%m-%d"`, `amount_sign = "split"` (separate Debit/Credit columns)
- Category column: `Category` (Dining, Merchandise, etc.)
- New `AmountSign::SplitColumns` needed: `amount = -Debit` if present, else `+Credit`

**Bilt** (future) – add when CSV sample available.

### Parser extensions

Two new capabilities needed in the generic parser:

1. **`AmountSign::SplitColumns`** – separate debit/credit columns merged into single amount. Requires adding `credit_column: Option<String>` to `ColumnMapping`.

2. **Preamble skipping** – scan rows until we find one matching expected column names. BofA needs this; other banks may too. Generic solution: if the expected header columns aren't in row 1, keep scanning.

3. **Balance column extraction** – optional `balance_column: Option<String>` on `FormatSchema`. If present, extract last row's balance for snapshot. Works for SoFi (`Current balance`) and BofA (`Running Bal.`).

## Core logic additions (penny-core)

### `import/mod.rs` changes

Extend `FormatSchema` and `ColumnMapping`:
```rust
pub struct ColumnMapping {
    pub date: String,
    pub amount: String,
    pub description: String,
    pub category: Option<String>,
    pub reference: Option<String>,
    pub credit: Option<String>,   // NEW: for SplitColumns (e.g. "Credit")
    pub balance: Option<String>,  // NEW: for snapshot extraction (e.g. "Current balance")
}

pub enum AmountSign {
    Standard,
    FlipSign,
    SplitColumns,  // NEW: -Debit if present, else +Credit
}
```

Extend `parse_csv`:
- `SplitColumns`: read debit + credit columns, combine into single amount
- Preamble skipping: if expected headers not in first row, scan until found
- Balance column: extract last row's value for snapshot

New return type:
```rust
pub struct ParseResult {
    pub transactions: Vec<RawTransaction>,
    pub ending_balance: Option<Decimal>,  // from balance column (last row)
}
```

Config-defined formats also get the new fields:
```toml
[[formats]]
name = "my-bank"
date_column = "Trans Date"
amount_column = "Debit"
credit_column = "Credit"       # optional, for split columns
balance_column = "Balance"     # optional, for snapshot
description_column = "Memo"
date_format = "%m/%d/%Y"
amount_sign = "split"          # "standard", "flip", or "split"
```

### `import/formats.rs`
- `pub fn sofi() -> FormatSchema`
- `pub fn bofa() -> FormatSchema`
- `pub fn capital_one() -> FormatSchema`
- `pub fn all_formats() -> Vec<FormatSchema>` – registry for auto-detection
- `pub fn detect_format(headers: &[&str]) -> Option<FormatSchema>`

### `db/balance.rs`
- `pub fn upsert_snapshot(conn: &Connection, account_id: i64, date: &str, balance: &str) -> Result<(), PennyError>`
- `pub fn compute_account_balance(conn: &Connection, account_id: i64) -> Result<Decimal, PennyError>`
- `pub fn query_net_worth(conn: &Connection) -> Result<Vec<BalanceRow>, PennyError>`

### Format auto-detection

```rust
pub fn detect_format(headers: &[&str]) -> Option<FormatSchema>
```

Match by unique header fingerprints:
- Amex: has `Reference` + `Extended Details`
- SoFi: has `Current balance` + `Status`
- BofA: has `Running Bal.`
- Capital One: has `Transaction Date` + `Posted Date` + `Card No.`

If exactly one matches → use it. Zero or multiple → require `--format`.

### Cross-source dedup

Same as before – informational flagging, not auto-merge.

- `pub fn find_potential_duplicates(conn: &Connection) -> Result<Vec<DuplicateGroup>, PennyError>`
- Match criteria: same date, same absolute amount, similar description
- Conservative: exact date + exact amount + high string similarity

## CLI additions (penny-cli)

### `penny net-worth`

```
Net Worth: February 2026

Account               Type        Balance
────────────────────────────────────────────
Amex Gold             credit     -$1,234.56
Venture X             credit       -$567.89
BofA Checking         checking      $77.77
SoFi Savings          savings   $24,589.15
────────────────────────────────────────────
Net Worth                        $22,864.47
```

### `penny import` changes
- Auto-detect format from headers if `--format` not specified
- Extract balance from CSV when available (SoFi, BofA)
- Upsert balance snapshot after import
- Show which format was detected: "Detected format: sofi"

### `penny balance set <account> <amount>`

Manual balance override for accounts without CSV balance data.

### `penny duplicates`

```
Potential cross-source duplicates:

  2026-02-09  $8.68  "COSTCO WHSE" (BofA Checking)
  2026-02-09  $8.68  "COSTCO WHSE #0243" (Venture X)
  Reason: same date, amount, similar merchant

  Found 1 potential duplicate group.
```

## Test fixtures

Copy sanitized versions of user CSVs to `tests/fixtures/`:
- `sofi_sample.csv` – 3-5 representative rows
- `bofa_sample.csv` – include preamble + 3-5 data rows
- `capital_one_sample.csv` – 3-5 rows with debit and credit examples

## Steps

1. [ ] Extend `AmountSign` with `SplitColumns`, add `credit_column` to `ColumnMapping`
2. [ ] Extend `parse_csv` for `SplitColumns` mode + tests
3. [ ] Extend `parse_csv` for preamble skipping (BofA) + tests
4. [ ] Add `ParseResult` with `ending_balance` extraction + tests
5. [ ] Add SoFi format schema + tests with sample CSV
6. [ ] Add BofA format schema + tests with sample CSV
7. [ ] Add Capital One format schema + tests with sample CSV
8. [ ] Add format auto-detection from headers + tests
9. [ ] Add balance snapshot upsert + net worth query + tests
10. [ ] Wire balance snapshot population into import flow
11. [ ] Add `net-worth` CLI command
12. [ ] Add `balance set` CLI command
13. [ ] Add cross-source duplicate detection logic + tests
14. [ ] Add `duplicates` CLI command
15. [ ] Integration tests: import all 4 formats → net-worth → duplicates

## Verification

| Step | Verify |
|------|--------|
| SoFi parse | Amounts, dates, types all correct; balance extracted |
| BofA parse | Preamble skipped; transactions parsed; running balance extracted |
| Capital One parse | Debit/Credit merged correctly; categories mapped |
| Auto-detect | Each CSV detected correctly; ambiguous headers → error |
| Balance snapshots | SoFi/BofA use CSV balance; Amex/CapOne use computed sum |
| Net worth | All accounts shown; total correct |
| Duplicates | Cross-account matches flagged; within-account not flagged |
| Full flow | Import 4 CSVs → net-worth → duplicates → all correct |

## Open questions

1. ~~CSV samples needed~~ – resolved: Amex, SoFi, BofA, Capital One Venture X
2. BofA preamble: auto-detect header row (scan for `Date,Description,Amount`). Simpler than requiring user to edit CSV.
3. Bilt: add when CSV sample is available. Likely simple format (rent payments).
