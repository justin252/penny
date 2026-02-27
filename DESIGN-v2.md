# Penny – Design v2

> Supersedes milestone ordering in DESIGN.md. M0 complete; M9–M12 deferred.

## Architecture

**penny-core is the product.** CLI and server are interchangeable thin shells.

```
┌─────────────┐     ┌─────────────┐
│  penny-web  │     │  penny-cli  │
│  (React)    │     │  (clap)     │
└──────┬──────┘     └──────┬──────┘
       │ HTTP              │ Rust fn calls
       ▼                   ▼
┌─────────────┐     ┌─────────────┐
│penny-server │     │             │
│  (axum)     │─────│ penny-core  │──→ [SQLite]
└─────────────┘     │  (library)  │
                    └─────────────┘
```

**Model B:** CLI calls penny-core directly (sync, no tokio). Server exists to serve the UI. Both are thin shells over penny-core.

### Workspace

```
penny/
├── penny-core/      # library: models, DB, logic
├── penny-cli/       # sync binary: import, spending, balance
├── penny-server/    # async binary: axum API
└── penny-web/       # React SPA (Vite + shadcn/ui)
```

### Tech decisions

| Decision | Rationale |
|----------|-----------|
| rusqlite stays | `Mutex<Connection>` bridges sync→async in server |
| Separate penny-server crate | Clean async boundary; penny-cli stays sync |
| Schema evolution via `CREATE TABLE IF NOT EXISTS` | No migration framework needed yet |
| shadcn/ui + recharts | Polished components; recharts included with shadcn |
| rust-embed | Serve built React assets from penny-server binary |
| utoipa | OpenAPI spec generation from Rust types |

---

## Milestone Sequence

| # | Milestone | Depends on | Status |
|---|-----------|------------|--------|
| 0 | Automated expense ledger | – | done |
| 1 | Multi-source ingestion | M0 | [ ] |
| S | API + UI scaffold | M1 | [ ] |
| 4 | Subscription detection | M0 | [ ] |
| 7 | Budgeting & goals | M0 | [ ] |
| 2 | Receipts & reimbursement | M0 | [ ] |
| 3 | Split expenses | M0 | [ ] |
| 5 | CC optimization | M1 | [ ] |
| 6 | Income & cash flow | M4 | [ ] |
| 8 | Investing & portfolio | M1 | [ ] |

### Execution order

**Sequential (core plumbing):**
1. M1: Multi-source ingestion
2. S: API + UI scaffold

**Parallel tier 1** (independent, after S merges):
- M4: Subscription detection
- M7: Budgeting & goals
- M2: Receipts & reimbursement
- M3: Split expenses

**Parallel tier 2** (after tier 1 merges):
- M5: CC optimization (needs M1 accounts)
- M6: Income & cash flow (needs M4 recurring detection)
- M8: Investing & portfolio (needs M1 account model)

### Execution strategy

- **Stacked PRs (Graphite):** M1 → S are sequential; stack them with `gt create` / `gt submit`
- **Worktrees:** Tier 1 milestones run in parallel worktrees. Tier 2 same
- Each milestone: plan (design doc) → TDD core logic → CLI → API endpoint → UI view
- `cargo test && cargo clippy && cargo fmt --check` before every commit

---

## Plan index

Each milestone has a detailed plan in `plans/`. Design doc written before implementation.

| Milestone | Plan | Design doc |
|-----------|------|------------|
| M1 | [`plans/m1-multi-source.md`](plans/m1-multi-source.md) | `docs/m1-design.md` (written at impl time) |
| S | [`plans/ms-api-ui-scaffold.md`](plans/ms-api-ui-scaffold.md) | `docs/ms-design.md` |
| M4 | [`plans/m4-subscriptions.md`](plans/m4-subscriptions.md) | `docs/m4-design.md` |
| M7 | [`plans/m7-budgeting.md`](plans/m7-budgeting.md) | `docs/m7-design.md` |
| M2 | [`plans/m2-receipts.md`](plans/m2-receipts.md) | `docs/m2-design.md` |
| M3 | [`plans/m3-splits.md`](plans/m3-splits.md) | `docs/m3-design.md` |
| M5 | [`plans/m5-cc-optimization.md`](plans/m5-cc-optimization.md) | `docs/m5-design.md` |
| M6 | [`plans/m6-cashflow.md`](plans/m6-cashflow.md) | `docs/m6-design.md` |
| M8 | [`plans/m8-investing.md`](plans/m8-investing.md) | `docs/m8-design.md` |

---

## Per-milestone pattern

Each milestone session:
1. Write `docs/mN-design.md` (expand plan into full spec with schema DDL, types, function signatures)
2. TDD for core logic; test-after for wiring
3. Each step: core logic → CLI command → API endpoint → UI view
4. Verify: `cargo test && cargo clippy && cargo fmt --check`
5. Checkpoint: commit, push, PR

---

## Deferred (M9–M12)

- M9: News → investing pipeline
- M10: Tax optimization
- M11: Debt management
- M12: AI layer (Claude NL queries, anomaly detection, receipt OCR)

These depend on M1–M8 being solid. Will plan when ready.

---

## Open questions

1. **CSV samples** – user provides bank CSVs before M1 implementation starts
2. **Price data for M8** – API vs manual for stock prices? Defer decision until M8 planning
3. **Daemon** – penny-server doubles as daemon for scheduled tasks? Or separate binary? Defer until needed
