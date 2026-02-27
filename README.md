# Penny

Personal finance CLI. Import bank CSVs, categorize transactions, track spending.

## Quick start

```sh
cargo build
cargo run -p penny-cli -- --help
```

## Usage

```sh
# Import transactions
penny import activity.csv --format amex --account "Amex Gold" --account-type credit

# Preview without writing
penny import activity.csv --format amex --account "Amex Gold" --dry-run

# View spending breakdown
penny spending --month 2026-02
penny spending --all
penny spending --category Food

# View account balances
penny balance
penny balance --account "Amex Gold"

# Track reimbursements (M2)
penny reimburse flag 42 --owed-by "Employer" --receipt receipt.pdf
penny reimburse submit 1
penny reimburse done 1
penny reimburse status
penny reimburse list --status flagged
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

Tracked in `docs/m0-design.md`. M0 complete.

## Design

- `DESIGN.md` – vision, architecture, milestone roadmap
- `docs/m0-design.md` – M0 implementation plan and verification steps
