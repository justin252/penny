# Penny

Personal finance CLI. Rust workspace: `penny-core` (library) + `penny-cli` (binary).

## CLI conventions

North star: [clig.dev](https://clig.dev/)

### Output
- Human-readable by default. Detect TTY — disable color/formatting when piped.
- Respect `NO_COLOR` env var.
- Success output is brief, not silent — confirm what happened ("Imported 47 transactions").
- Errors → `stderr`, data → `stdout`.
- Suggest next action when it's non-obvious ("Run `penny spending` to see breakdown").
- No log-level prefixes (`ERR`, `WARN`) unless `--verbose`.

### Flags & arguments
- Positional args for the primary input (file path). Named flags for everything else.
- Both short and long forms for common flags (`-f`/`--format`, `-a`/`--account`).
- Kebab-case for multi-word flags (`--dry-run`, not `--dry_run`). Clap derive does this by default.
- Standard flag names: `--help`, `--version`, `--verbose`, `--quiet`, `--json`, `--no-color`.
- `--format` not `-f` for format (reserve single-letter flags for high-frequency use).

### Errors
- Rewrite errors for humans. Not "IoError: No such file", but "Can't read 'foo.csv': file not found".
- Include actionable suggestion when possible.
- Exit code 0 = success, 1 = general error, 2 = usage error.

### Config
- Precedence: flags → env vars → project config → user config (`~/.config/penny/config.toml`).
- XDG base dirs via `dirs` crate.
- Never require config — sensible defaults + flags should always work.

### Subcommands
- `penny <verb> [args]` — `import`, `spending`, `balance`.
- Consistent flag names across subcommands (e.g. `--account` means the same thing everywhere).
- No abbreviation matching. No catch-all default subcommand.
- Show brief help (with example) when subcommand is missing args.

## Rust conventions

### Project structure
- Workspace: `penny-core` (lib, no IO assumptions) + `penny-cli` (bin, owns IO/display).
- `thiserror` for library errors (`PennyError`), `anyhow` for CLI error handling.
- Clap derive API, not builder.

### Style
- `cargo fmt` + `cargo clippy` — no warnings.
- Prefer `&str` over `String` in function signatures where ownership isn't needed.
- No `unwrap()` in library code. `expect()` only for invariants with a message explaining why.
- Parse, don't validate — use strong types (`NaiveDate`, `Decimal`) at boundaries, not raw strings internally.

### Testing
- **TDD for logic**: parsing, categorization, hashing, config loading — write the test first, then implement to make it pass.
- **Test-after for wiring**: scaffold, CLI dispatch, DB init — verify it compiles/runs, then add tests.
- Unit tests in the same file (`#[cfg(test)] mod tests`).
- Integration tests in `tests/` dir for CLI-level behavior.
- Test against in-memory SQLite (`:memory:`) — no pollution of real data.
- `cargo test && cargo clippy && cargo fmt --check` must all pass before committing.

### Dependencies
- Minimize dependency count. Justify each crate.
- Pin major versions in `Cargo.toml`.
- Prefer library defaults over custom logic — use crate-provided validation, error handling, and behavior where available.

## Development workflow

- Implementation steps tracked in `docs/m0-design.md` as checkboxes. Check off each step after it passes verification. Link the PR in the checkbox.
- Each step must compile (`cargo build`) before moving to the next.
- Verify each step per the verification table in `docs/m0-design.md` → Local development.
- Design doc is the source of truth for what to build. Don't deviate without discussing.
- DB location: `~/.local/share/penny/penny.db`. Reset with `rm`. Inspect with `sqlite3`.
