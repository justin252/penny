# M0: Automated Expense Ledger

## Goal

`penny import activity.csv --format amex` → parse, categorize, store. `penny spending --month 2026-02` → categorized breakdown. `penny balance` → account totals.

**Workflow:** Download CSV from bank → `penny import file.csv --format <name>` → query with CLI. Format schemas map CSV columns to fields — adding a bank is config, not code. Manual CSV export for now; API/sync is future work.

---

## Schema

```sql
CREATE TABLE accounts (
    id           INTEGER PRIMARY KEY,
    name         TEXT NOT NULL UNIQUE,      -- "Amex Gold"
    account_type TEXT NOT NULL,             -- "credit", "checking", "savings"
    institution  TEXT,                      -- "Amex"
    created_at   TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE categories (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL,              -- "Restaurants"
    parent_id  INTEGER REFERENCES categories(id),
    full_path  TEXT NOT NULL UNIQUE,       -- "Food > Restaurants"
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE transactions (
    id          INTEGER PRIMARY KEY,
    account_id  INTEGER NOT NULL REFERENCES accounts(id),
    date        TEXT NOT NULL,             -- ISO 8601 "2026-02-15"
    amount      TEXT NOT NULL,             -- rust_decimal as TEXT
    description TEXT NOT NULL,             -- raw merchant string
    bank_category TEXT,                    -- raw bank classification, preserved for points/rewards
    category_id INTEGER REFERENCES categories(id),
    notes       TEXT,
    import_hash TEXT NOT NULL UNIQUE,      -- SHA256(account_id|date|amount|description|sequence)
    created_at  TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX idx_transactions_date ON transactions(date);
CREATE INDEX idx_transactions_account ON transactions(account_id);
CREATE INDEX idx_transactions_category ON transactions(category_id);

-- Created now, populated by future milestones
CREATE TABLE tags (
    id             INTEGER PRIMARY KEY,
    transaction_id INTEGER NOT NULL REFERENCES transactions(id),
    tag            TEXT NOT NULL,           -- "reimbursable", "shared", "deductible"
    created_at     TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(transaction_id, tag)
);

CREATE TABLE balance_snapshots (
    id         INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id),
    date       TEXT NOT NULL,
    balance    TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(account_id, date)
);
```

### Design decisions

- **`amount` as TEXT** — `rust_decimal` serialized; no floating point rounding. Ever.
- **`import_hash`** — deterministic dedup. Re-importing the same CSV is a no-op. Records grouped by (date, amount, description); sequence number assigned within each group. Hash includes sequence so identical transactions (two coffees same day) both import. When format provides a reference column (bank transaction ID), used instead of sequence for stronger dedup.
- **`bank_category`** — raw bank classification preserved as-is. Needed for future points/rewards optimization (M5) where bank categories determine reward rates.
- **`tags` table** — future modules (receipts, splits, tax) attach metadata without touching transactions. Decoupled by design.
- **`categories.full_path`** — denormalized for query speed. `parent_id` preserves hierarchy for tree ops.
- **Dates as TEXT (ISO 8601)** — SQLite's recommended approach. Sorts correctly.

---

## Format schemas

A `FormatSchema` describes how to parse any bank's CSV: which columns map to which fields, date format, amount sign convention, and bank-specific category mappings. One generic parser handles all formats.

```rust
pub struct FormatSchema {
    pub name: String,                              // "amex"
    pub columns: ColumnMapping,
    pub date_format: String,                       // chrono strftime, e.g. "%m/%d/%Y"
    pub amount_sign: AmountSign,                   // Standard | FlipSign
    pub category_mapping: Vec<CategoryMap>,
}

pub struct ColumnMapping {
    pub date: String,                              // CSV header name → date field
    pub amount: String,
    pub description: String,
    pub category: Option<String>,                  // not all CSVs have one
    pub reference: Option<String>,                 // bank transaction ID, stronger dedup when available
}

pub enum AmountSign {
    Standard,   // negative = expense (already correct)
    FlipSign,   // positive = expense, needs negation (Amex)
}

pub struct CategoryMap {
    pub pattern: String,                           // "Restaurant-*"
    pub category: String,                          // "Food > Restaurants"
    pub subcategory_delimiter: Option<String>,      // "-" → extracts subcategory after delimiter
}
```

### Built-in schemas

Compiled into the binary. Users don't need config for supported banks.

**Amex** (`amex`):

| Field | Value |
|-------|-------|
| `date` | `"Date"` (MM/DD/YYYY) |
| `description` | `"Description"` |
| `amount` | `"Amount"` (FlipSign — positive=purchase) |
| `category` | `"Category"` (Type-Subtype format) |
| `reference` | `"Reference"` (bank transaction ID for dedup) |

Ignored columns: Extended Details, Appears On Your Statement As, Address, City/State, Zip Code, Country. Extended Details and Address contain embedded newlines (properly quoted). The `csv` crate handles this.

### Config-defined schemas

Users can add formats for any CSV in `config.toml`:

```toml
[[formats]]
name = "my-bank"
date_column = "Trans Date"
amount_column = "Amount"
description_column = "Memo"
date_format = "%Y-%m-%d"
amount_sign = "standard"   # "standard" (negative=expense) or "flip" (positive=expense)
# category_column = "Category"   # optional
```

Config format with same name overrides built-in. Users can fix a built-in schema or add arbitrary CSVs without code changes.

### Format resolution

`--format` flag required (or `default_format` in config). No auto-detection for M0.

Resolution order: config `[[formats]]` → built-in → error.

---

## Amount convention

Normalize at import: **negative = expense, positive = income/credit**. Schema's `amount_sign` controls whether to flip. Spending queries are bank-agnostic: `WHERE amount < 0`.

---

## Categorization

Priority order:
1. **Config rules** — user overrides. Substring match, case-insensitive, first-match-wins.
2. **Bank category** — from format schema's category column (if present). Mapped via schema's `category_mapping`.
3. **No match** → stored as `Uncategorized`.

Bank categories are the default. Config rules override when you disagree. Both the raw bank category and penny's mapped category are stored — bank categories matter for rewards/points (M5), penny categories for budgeting.

### Bank category mapping

Category mappings live inside each `FormatSchema`. Bank category strings are bank-specific vocabulary — mapping is inherently per-format.

Wildcard matching: patterns ending with `*` match any string with that prefix. When `subcategory_delimiter` is set, the portion after the delimiter is appended as a subcategory. Note: config categorization rules use substring match (case-insensitive); bank category mappings use prefix-wildcard match.

**Amex built-in mappings** (delimiter: `"-"`):

```
Restaurant-*                      → Food > Restaurants [+ subcategory]
Merchandise & Supplies-Groceries  → Food > Groceries
Merchandise & Supplies-*          → Shopping
Entertainment-*                   → Entertainment
Transportation-*                  → Transport
Business Services-*               → Business
Fees & Adjustments-*              → Fees
Communication-*                   → Utilities > Communication
```

Example: `Restaurant-Bar & Café` → `Food > Restaurants > Bar & Café`.

### Config rules (`~/.config/penny/config.toml`)

```toml
default_account = "Amex Gold"
default_format = "amex"

# Override bank categories when you disagree
[[categorize.rules]]
pattern = "claude.ai"
category = "Software > AI"

[[categorize.rules]]
pattern = "grubhub"
category = "Food > Delivery"
```

Config is optional. Without it, `--format` is required and bank categories do the work.

---

## CLI interface

```
penny [--verbose | --quiet] [--json] <command>
penny import <file> --format FORMAT [--account NAME] [--account-type TYPE] [--dry-run]
penny spending [--month YYYY-MM] [--category PATH] [--all]
penny balance [--account NAME]
```

### Global flags

- `--verbose` / `--quiet` — control output level
- `--json` — machine-readable output (on `spending` and `balance`)

### `penny import activity.csv --format amex`

```
Imported 47 transactions (3 duplicates skipped)
Account: Amex Gold
Date range: 2026-01-15 to 2026-02-14
Categorized: 44/47 (3 uncategorized)
```

- `--format` selects schema (or uses config `default_format`)
- `--account-type credit|checking|savings` — required on first import for a new account, ignored if account exists
- `--dry-run` — preview what would be imported without writing to DB
- Creates account if it doesn't exist (from `--account` or config `default_account`)
- Skips duplicates via `import_hash`

### `penny spending --month 2026-02`

```
Spending: February 2026

Category                Amount     Txns
─────────────────────────────────────────
Food > Restaurants      $342.50       12
Food > Groceries        $287.33        6
Transport               $156.00        8
Shopping                $89.99         2
Uncategorized           $45.00         3
─────────────────────────────────────────
Total                   $920.82       31
```

- Defaults to current month; `--month YYYY-MM` for a specific month; `--all` for all time
- `--category` filters to a subtree (e.g. `--category Food` shows all Food subcategories)

### `penny balance`

```
Account              Type       Balance
────────────────────────────────────────
Amex Gold            credit    -$1,234.56
────────────────────────────────────────
Total                          -$1,234.56
```

Balance is computed from transaction history (SUM of amounts per account).

**Note:** Balance reflects only imported transactions. If you start importing mid-year, it won't match your actual account balance. `balance_snapshots` (future milestone) will allow setting a known starting balance.

---

## Architecture

penny-cli calls penny-core functions directly — no HTTP API, no serialization. Public functions and types in penny-core are the contract. When M13 adds `penny serve`, axum handlers wrap the same core functions. CLI and HTTP are both thin shells over penny-core.

---

## Project structure

```
penny/
├── Cargo.toml                    # workspace root
├── penny-core/                   # library crate
│   ├── Cargo.toml
│   └── src/
│       ├── lib.rs
│       ├── error.rs              # PennyError (thiserror)
│       ├── config.rs             # Config, load from TOML
│       ├── models/
│       │   ├── mod.rs
│       │   ├── account.rs
│       │   ├── transaction.rs    # Transaction, RawTransaction
│       │   └── category.rs
│       ├── db/
│       │   ├── mod.rs            # init_db(), connection management
│       │   ├── schema.sql        # CREATE TABLE IF NOT EXISTS statements
│       │   ├── accounts.rs
│       │   ├── transactions.rs
│       │   └── categories.rs
│       ├── import/
│       │   ├── mod.rs            # FormatSchema types, parse_csv(), resolve_format()
│       │   └── formats.rs        # built-in schema definitions (amex, etc.)
│       └── categorize/
│           ├── mod.rs            # categorize() orchestrator
│           └── rules.rs          # Rule matching
├── penny-cli/                    # binary crate
│   ├── Cargo.toml
│   └── src/
│       ├── main.rs               # fn main(), clap dispatch
│       └── commands/
│           ├── mod.rs
│           ├── import.rs
│           ├── spending.rs
│           └── balance.rs
```

---

## Key types

```rust
// RawTransaction — output of parse_csv(), before DB insertion
pub struct RawTransaction {
    pub date: NaiveDate,
    pub amount: Decimal,
    pub description: String,
    pub bank_category: Option<String>,
}

// Generic CSV parser — one function for all formats
pub fn parse_csv(reader: impl Read, schema: &FormatSchema) -> Result<Vec<RawTransaction>>;

// Format resolution — config override → built-in → error
pub fn resolve_format(name: &str, config: &Config) -> Result<FormatSchema>;

// PennyError — library errors
#[derive(Debug, thiserror::Error)]
pub enum PennyError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("import error: {0}")]
    Import(String),
    #[error("config error: {0}")]
    Config(String),
}
```

---

## Dependencies

| Crate | Why |
|-------|-----|
| `rusqlite` (bundled) | Sync SQLite |
| `clap` (derive) | CLI parsing |
| `serde` + `toml` | Config deserialization |
| `csv` | CSV parsing |
| `chrono` | Date handling |
| `rust_decimal` | Exact money arithmetic |
| `anyhow` | CLI error handling |
| `thiserror` | Library error types |
| `dirs` | XDG paths |
| `sha2` | Deterministic import hashing |

---

## Implementation steps

Each step compiles and is independently testable. TDD where natural: write tests first for pure logic (parsing, categorization, hashing), test-after for infrastructure (scaffold, wiring).

- [x] **1. Workspace scaffold** — Cargo workspaces, lib vs bin ([#3](https://github.com/justin252/penny/pull/3))
- [x] **2. Clap CLI skeleton** — derive macros, enums, match ([#3](https://github.com/justin252/penny/pull/3))
- [x] **3. Models in penny-core** — modules, structs, visibility *(test-first)* ([#8](https://github.com/justin252/penny/pull/8))
- [x] **4. Config loading** — serde, `?` operator, Result *(test-first)* ([#9](https://github.com/justin252/penny/pull/9))
- [x] **5. SQLite + schema init** — rusqlite, SQL, error handling ([#10](https://github.com/justin252/penny/pull/10))
- [x] **6. Category seeding** — string processing, SQL *(test-first)* ([#11](https://github.com/justin252/penny/pull/11))
- [x] **7a. FormatSchema types + `parse_csv()`** — structs, enums, generics *(test-first)* ([#12](https://github.com/justin252/penny/pull/12))
- [x] **7b. Built-in amex schema in `formats.rs`** — module organization ([#12](https://github.com/justin252/penny/pull/12))
- [x] **7c. `resolve_format()` + config deserialization** — serde, HashMap *(test-first)* ([#12](https://github.com/justin252/penny/pull/12))
- [x] **8. Categorization engine** — borrowing, slices *(test-first)* ([#13](https://github.com/justin252/penny/pull/13))
- [x] **9. Import command** — integration, hashing *(test-first)* ([#14](https://github.com/justin252/penny/pull/14))
- [x] **10. Spending command** — SQL joins, aggregation *(test-first)* ([#15](https://github.com/justin252/penny/pull/15))
- [x] **11. Balance command** — SQL aggregation, formatting *(test-first)* ([#16](https://github.com/justin252/penny/pull/16))
- [x] **12. Polish** — integration tests, clippy, fmt ([#17](https://github.com/justin252/penny/pull/17))

---

## Local development

### Database

- **Location:** `~/.local/share/penny/penny.db`. Created on first run.
- **Schema init:** `CREATE TABLE IF NOT EXISTS` on connect. No versioned migrations for M0.
- **Dev reset:** `rm ~/.local/share/penny/penny.db` — fresh start on next run.
- **Inspect:** `sqlite3 ~/.local/share/penny/penny.db` — query tables, verify data.
- **Tests:** in-memory SQLite (`:memory:`) — no test pollution of real data.

### Verification at each step

| After step | How to verify |
|------------|---------------|
| 1 (scaffold) | `cargo build` compiles both crates |
| 2 (CLI skeleton) | `cargo run -p penny-cli -- --help` shows subcommands |
| 4 (config) | `cargo test` — load sample config, assert values |
| 5 (SQLite) | `cargo run -p penny-cli` creates DB file, `sqlite3` shows tables |
| 7 (parser) | `cargo test` — parse sample CSV fixture, assert field values |
| 9 (import) | `penny import tests/fixtures/amex_sample.csv --format amex --account "Test" --account-type credit` → inspect DB |
| 10 (spending) | `penny spending` → shows categorized totals from imported data |
| 11 (balance) | `penny balance` → shows account total |
| 12 (polish) | `cargo test && cargo clippy && cargo fmt --check` — all green |

### Testing

- `cargo test` — unit tests (in-file `#[cfg(test)]`) + integration tests (`tests/` dir)
- `cargo clippy` + `cargo fmt --check` — lint and format
- Sample Amex CSV fixture in `tests/fixtures/amex_sample.csv`
- Integration test: import fixture → query spending → assert category totals
- All tests must pass before committing

---

## Open questions

Decide during implementation, not blockers for this design:

- **`import_hash` sequence stability** — sequence is assigned by CSV row order within each (date, amount, description) group. If a bank reorders rows between exports, sequence numbers shift and cause duplicate inserts. Reference column (when available) avoids this. Is CSV row order stable enough for banks without a reference column, or do we need a secondary sort key?
- **`--account-type` omitted on first import** — error with suggestion ("Add `--account-type credit` to create the account"), or default to `checking`?
- **Malformed CSV rows** — skip-and-warn (log to stderr, continue importing valid rows), or fail the whole import? Skip-and-warn is more user-friendly but risks silent data loss.
- **`balance` display for credit cards** — negative balance (matches internal convention: spent money = negative) or positive "amount owed" (matches user mental model)?

---

## Not in M0

- Tags (table exists, not populated)
- Balance snapshots (table exists, not populated)
- Regex categorization rules
- Interactive categorization
- Edit/delete commands
- Auto-detection of format from CSV headers
- API server / web UI / daemon
