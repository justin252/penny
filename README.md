# Penny

Personal finance CLI. Import bank CSVs, categorize transactions, track spending.

## Quick start

```sh
cargo build
cargo run -p penny-cli -- --help
```

## Usage

```sh
# Import transactions (step 9 — not yet implemented)
penny import activity.csv --format amex --account "Amex Gold" --account-type credit

# View spending (step 10 — not yet implemented)
penny spending --month 2026-02

# View balances (step 11 — not yet implemented)
penny balance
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

Tracked in `docs/m0-design.md`. Current status: steps 1–5 complete, step 6 next.

## Design

- `DESIGN.md` — vision, architecture, milestone roadmap
- `docs/m0-design.md` — M0 implementation plan and verification steps
