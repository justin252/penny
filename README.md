# Penny

Personal finance CLI. Import bank CSVs, categorize transactions, track spending and net worth across multiple accounts.

## Quick start

```sh
cargo build
cargo run -p penny-cli -- --help
```

## Usage

```sh
# Import transactions (auto-detects format from CSV headers)
penny import activity.csv --account "Amex Gold" --account-type credit

# Specify format explicitly
penny import activity.csv --format amex --account "Amex Gold" --account-type credit

# Preview without writing
penny import activity.csv --account "Amex Gold" --dry-run

# View spending breakdown
penny spending --month 2026-02
penny spending --all
penny spending --category Food

# View account balances (computed from transactions)
penny balance
penny balance --account "Amex Gold"

# View net worth across all accounts (uses balance snapshots when available)
penny net-worth

# Set manual balance for an account
penny balance set "Amex Gold" -1234.56
penny balance set "Amex Gold" -1234.56 --date 2026-02-15

# Check for potential cross-source duplicates
penny duplicates
```

## Supported formats

| Format | Auto-detected | Amount handling | Balance column |
|--------|--------------|-----------------|----------------|
| Amex | Yes | FlipSign (positive = expense) | No |
| SoFi | Yes | Standard | Current balance |
| BofA | Yes (preamble skipped) | Standard | Running Bal. |
| Capital One | Yes | Split Debit/Credit columns | No |

Custom formats can be added via `~/.config/penny/config.toml`:

```toml
[[formats]]
name = "my-bank"
date_column = "Trans Date"
amount_column = "Amount"
description_column = "Memo"
date_format = "%m/%d/%Y"
amount_sign = "standard"  # "standard", "flip", or "split"
# credit_column = "Credit"   # for split mode
# balance_column = "Balance" # for snapshot extraction
```

## Local development

### Build & test

```sh
cargo build                # compile
cargo test                 # unit + integration tests
cargo clippy               # lint
cargo fmt --check          # format check
```

### Database

Created automatically on first run at `~/.local/share/penny/penny.db`.

```sh
# Inspect
sqlite3 ~/.local/share/penny/penny.db ".tables"
sqlite3 ~/.local/share/penny/penny.db ".schema"
sqlite3 ~/.local/share/penny/penny.db "SELECT * FROM transactions LIMIT 10;"

# Reset (re-run penny to recreate)
rm ~/.local/share/penny/penny.db
```

### Config

Optional. Located at `~/.config/penny/config.toml`. See `docs/m0-design.md` for format.

### Project structure

```
penny/
├── penny-core/     # library: models, DB, import, categorization
└── penny-cli/      # binary: clap CLI
```

## Implementation progress

- M0: Automated expense ledger (complete)
- M1: Multi-source ingestion (complete)

## Design

- `DESIGN.md` -- vision, architecture, milestone roadmap
- `docs/m0-design.md` -- M0 implementation plan and verification steps
- `plans/m1-multi-source.md` -- M1 design spec
