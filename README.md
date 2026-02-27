# Penny

Personal finance CLI. Import bank CSVs, categorize transactions, track spending, set budgets, and manage savings goals.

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

# Set a monthly budget
penny budget set "Food" 500
penny budget set "Food > Restaurants" 200 --alert-threshold 0.9

# View budget status (defaults to current month)
penny budget
penny budget --month 2026-03

# Remove a budget
penny budget rm 1

# Create a savings goal
penny goal set "Emergency Fund" 10000
penny goal set "Vacation" 3000 --deadline 2026-08-01 --account Savings

# Add funds toward a goal
penny goal add 1 500

# View all goals
penny goal
penny goal --status active

# Complete or cancel a goal
penny goal complete 1
penny goal cancel 2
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

- `DESIGN.md` — vision, architecture, milestone roadmap
- `docs/m0-design.md` — M0 implementation plan and verification steps
