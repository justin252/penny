# Penny — Personal Finance Assistant

## Problem Statement
Personal finances spread across cards, accounts, apps, and spreadsheets. No unified system working on your behalf. Specific pain points:

1. **Expense tracking** — manual categorization across multiple accounts, no single source of truth for spending
2. **Receipt reimbursement** — eligible expenses pile up unsubmitted, deadlines missed, no tracking of submitted vs pending vs reimbursed
3. **Subscription management** — free trials forgotten → unwanted charges, no visibility into total recurring spend, no reminders before renewal/expiry
4. **Credit card optimization** — multiple cards with different reward structures, sign-up bonus spending targets hard to track, not always using optimal card per category
5. **Split expenses** — shared costs not tracked in real-time, receipts accumulate, big awkward Venmo request instead of timely settlements
6. **Tax optimization** — deductible expenses not flagged as they happen, tax impact not considered proactively, manual gathering at tax time
7. **Points/miles optimization** — loyalty balances scattered, earn rates and redemption value not maximized, overlaps with credit card optimization
8. **Financial analytics** — spending data across disparate sources, no trend analysis or predictions, no algorithms working on your behalf
9. **Income & cash flow** — no forecasting of upcoming bills vs income, no early warning for shortfalls
10. **Investing & portfolio** — holdings scattered across brokerages, no unified view of allocation/performance, no connection between market news and positions
11. **Budgeting & goals** — no spending limits or progress toward savings targets, no "what if" scenario planning
12. **Debt management** — no payoff optimization across loans, no refinance detection
13. **Insurance & benefits** — no visibility into whether current plans are optimal
14. **Major purchase planning** — no structured way to plan large expenses against budget and goals
15. **Rewards & deals** — optimization beyond credit cards (cashback portals, price drops, loyalty programs)
16. **AI-native features** — no natural language queries, anomaly detection, receipt OCR, or proactive financial advice

## Features & Requirements
- **Iterative:** each piece useful standalone before the whole system exists
- **No lock-in:** early decisions shouldn't constrain later ones
- **Automation-first:** minimize manual input, maximize programmatic access
- **Personal tool:** single-user, not a SaaS product

## Proposal

**Vision:** Personal finance OS — a unified net worth tracker with modules for each financial domain.

**Architecture layers:**
```
UI (web dashboard) → AI layer (Claude skills, NL queries) → Modules (domain logic) → CLI (automation) → Core (ledger) → Data (SQLite)
```

**Core = automated expense ledger.** Everything else layers on top:
- **Accounts** — checking, savings, credit, investment, loan
- **Transactions** — date, amount, description, category, tags
- **Categories** — hierarchical (Food > Restaurants > Coffee)
- **Balance snapshots** — net worth over time
- **Tags** — module claims on transactions (reimbursable, shared, deductible) — keeps modules decoupled from core

## Architecture

### Workspace structure
```
penny/
├── Cargo.toml              # workspace root
├── penny-core/             # library: models, queries, rules, import, categorization
│   └── src/
│       ├── lib.rs
│       ├── models/         # Account, Transaction, Category, Tag, BalanceSnapshot
│       ├── db/             # sqlx queries, migrations
│       ├── import/         # CSV parsers (trait-based, one impl per bank format)
│       ├── categorize/     # rules engine
│       └── modules/        # domain logic (receipts, subscriptions, splits, etc.)
├── penny-cli/              # binary: clap CLI + axum API server
│   └── src/
│       ├── main.rs         # #[tokio::main], clap dispatch
│       ├── commands/       # import, spending, balance, serve, daemon
│       └── api/            # axum routes, utoipa OpenAPI spec
└── penny-web/              # React/TS SPA (separate npm project)
    └── src/
        ├── api/            # generated types from OpenAPI spec
        └── ...             # React components, pages
```

### Tech stack
- **Language:** Rust (tokio async runtime) — learning goal + single-binary distribution
- **DB:** SQLite via sqlx — compile-time checked SQL queries, built-in migrations, async-native. Not an ORM: real SQL, mapped to Rust structs.
- **CLI:** clap
- **API:** axum + utoipa (auto-generated OpenAPI 3.0 spec)
- **Frontend:** React/TypeScript, types auto-generated from OpenAPI spec via openapi-typescript
- **Config:** TOML (`~/.config/penny/config.toml`)
- **Data:** `~/.local/share/penny/penny.db`

> **Note:** M0 diverged from this vision on some tech choices — `rusqlite` (sync) instead of `sqlx` (async), `FormatSchema` struct + generic parser instead of `trait BankParser`. These are M0 simplifications; async/trait-based design may return in later milestones. See `docs/m0-design.md` for what was actually built.

### Data flow
```mermaid
graph TD
    CSV["Bank CSVs"] -->|import| CLI["penny-cli"]
    CLI -->|commands| Core["penny-core"]
    Core -->|sqlx| DB[("SQLite")]
    Config["config.toml"] -.->|settings| Core

    CLI -->|"penny serve"| API["axum API"]
    API --> Core
    Web["penny-web"] -->|"/api/*"| API
    API -->|"OpenAPI spec"| Web

    Daemon["penny daemon"] -->|scheduled| Core
```

### Interfaces (all share penny-core)
- `penny import <file>` — parse + categorize + insert
- `penny spending [--month] [--category]` — query + display
- `penny balance` — net worth snapshot
- `penny serve` — start HTTP API (axum)
- `penny daemon` — background scheduler (future)

### API → Frontend type pipeline
1. Rust structs derive `Serialize` + `utoipa::ToSchema`
2. axum handlers annotated with `#[utoipa::path(...)]`
3. OpenAPI spec served at `/api/docs` or exported as JSON
4. `openapi-typescript` generates TS types in penny-web build
5. React imports generated types — fully typed API calls, no manual sync

### Import parser pattern (trait-based)
```rust
trait BankParser {
    fn parse(reader: impl Read) -> Result<Vec<RawTransaction>>;
}
// One impl per bank: ChaseParser, AmexParser, etc.
```

### Future scaling path
- SQLite → PostgreSQL: sqlx supports both, swap connection pool
- Single-user → multi-user: add auth layer to axum, user_id on models
- Local → hosted: containerize `penny serve`, deploy frontend as static site

## Milestones

Implementation details for each milestone live in dedicated design docs (`docs/m0-design.md`, etc.), written when starting that milestone.

### M0: Automated expense ledger (core)

*By the end:* `penny import chase.csv` ingests transactions into SQLite. `penny spending --month 2026-02` shows categorized spending. `penny balance` shows account balance.

*Why:* Foundation everything builds on. No ledger = no product. The "can I actually replace my spreadsheet?" test.

*Technical:*
- SQLite schema: accounts, transactions, categories tables + sqlx migrations
- CSV parser trait + first implementation (pick one bank)
- Rules-based categorizer (merchant string → category mapping, configurable via TOML)
- clap CLI scaffold with import, spending, balance commands

*Components:* penny-core (models, db, import, categorize), penny-cli (main, commands)

---

### M1: Multi-source ingestion

*By the end:* Import from multiple banks/cards in one command. Transactions deduped across sources. `penny balance` shows all accounts + total net worth.

*Why:* Real finances span multiple accounts. Single-source is a toy. This is where it becomes genuinely useful.

*Builds on:* M0 import system (extend to multiple parsers), M0 transactions (dedup).

*Technical:*
- Additional parser implementations (Chase, Amex, etc.)
- Dedup algorithm (fuzzy match on date + amount + description within window)
- Account model (type, institution, last_synced)
- Net worth calculation (sum of account snapshots)

*Components:* penny-core (import/parsers, db/dedup, models/account)

---

### M2: Receipts + reimbursement

*By the end:* Flag a transaction as reimbursable, attach a receipt image, track submission status. `penny reimburse status` → "you're owed $847 — $500 pending from employer, $347 submitted to Expensify."

*Why:* Real money left on the table when reimbursements slip. #1 original pain point.

*Builds on:* M0 transactions (flag as reimbursable, attach metadata).

*Technical:*
- Reimbursement model (transaction_id, receipt_path, owed_by, status enum)
- File storage for receipt images (local dir, path in DB)
- Status state machine: flagged → submitted → reimbursed
- CLI: `penny reimburse flag <txn>`, `penny reimburse submit <txn>`, `penny reimburse status`

*Components:* penny-core (modules/receipts), penny-cli (commands/reimburse)

---

### M3: Split expenses + settlement

*By the end:* Mark a dinner as shared 3-ways, see running balance per person. `penny splits summary` → "Alice owes you $45, you owe Bob $12."

*Why:* Shared expenses are constant friction. Exact balances enable timely settlement instead of awkward quarterly reconciliation.

*Builds on:* M0 transactions (mark as shared, compute per-person splits).

*Technical:*
- Split model (transaction_id, person, share_amount)
- Person model (name, venmo_handle)
- Running balance calculator per person
- CLI: `penny split <txn> --with alice,bob`, `penny splits summary`

*Components:* penny-core (modules/splits), penny-cli (commands/splits)

---

### M4: Subscription detection

*By the end:* Auto-detects recurring charges from transaction history. `penny subscriptions` → list of detected subscriptions with total monthly recurring spend. Alerts for upcoming renewals and zombie subscriptions.

*Why:* Average person has 5+ forgotten subscriptions. Passive detection from existing data — no manual entry needed.

*Builds on:* M0 transaction history (pattern-match for recurring charges).

*Technical:*
- Pattern matching on transaction history (same merchant, ~same amount, regular interval)
- Subscription model (merchant, amount, frequency, next_expected, status)
- Detection algorithm: group by normalized merchant, check periodicity
- Alert system (CLI output initially, could become notifications)

*Components:* penny-core (modules/subscriptions), penny-cli (commands/subscriptions)

---

### M5: CC optimization

*By the end:* `penny cards report` → "You used Chase Sapphire for $200 in groceries but Amex Gold gets 4x there — you left ~$6 in rewards on the table this month." Track sign-up bonus progress.

*Why:* Most people leave hundreds/year in rewards on the table by using the wrong card.

*Builds on:* M0 categories (reward rates per category), M1 accounts (which card was used).

*Technical:*
- Card reward model (card × category → reward_rate)
- Transaction → card mapping (from account/source)
- Opportunity cost calculator (actual_rate vs best_rate per transaction)
- Sign-up bonus tracker (card, spend_target, period, progress)

*Components:* penny-core (modules/cards), penny-cli (commands/cards)

---

### M6: Income + cash flow

*By the end:* `penny cashflow` → "Income this month: $X. Bills due: $Y. Projected surplus: $Z. Warning: rent + insurance hit the same week."

*Why:* Cash flow blindness causes overdrafts and missed opportunities. Forecasting turns reactive into proactive.

*Builds on:* M0 transactions (income detection), M4 recurring detection (reuse for bill forecasting).

*Technical:*
- Income detection from transactions (large regular deposits)
- Recurring bill detection (reuse M4 subscription detection for outflows)
- Forecasting model (known recurring in/out + projected based on history)
- Calendar view of upcoming cash events

*Components:* penny-core (modules/cashflow), penny-cli (commands/cashflow)

---

### M7: Budgeting + goals

*By the end:* Set "$500/month dining" budget, get alert at 80%. Set "save $5K for trip by June" goal with progress tracking. `penny budget status` shows all budgets with spend-to-date.

*Why:* Tracking without limits is just watching. Budgets create intentionality. Goals connect spending to purpose.

*Builds on:* M0 categories and spending queries (budget limits and tracking).

*Technical:*
- Budget model (category, period, limit, alert_threshold)
- Goal model (name, target_amount, deadline, linked_account)
- Progress tracking against actuals from transaction data
- "What if" scenario engine (if I cut dining by 20%, I hit goal X weeks earlier)

*Components:* penny-core (modules/budgets), penny-cli (commands/budget)

---

### M8: Investing + portfolio

*By the end:* See all holdings across brokerages in one view. `penny portfolio` → asset allocation, total value, performance over time, dividend income.

*Why:* Portfolio fragmentation across Schwab/Fidelity/Robinhood is universal. Unified view enables informed allocation decisions.

*Builds on:* M1 account model and import system (extend to brokerage data).

*Technical:*
- Holdings model (account, ticker, shares, cost_basis)
- Position tracking with historical prices (API or manual)
- Performance calculation (time-weighted return)
- Dividend model (ticker, date, amount)
- Brokerage CSV parsers (extend import trait)

*Components:* penny-core (modules/investing), penny-cli (commands/portfolio)

---

### M9: News → investing pipeline

*By the end:* News aggregator surfaces an article → create investment thesis in penny → link to positions → track conviction and thesis validity over time.

*Why:* Connects information consumption to investment action. Closes the loop between "I read something interesting" and "I should/shouldn't act on it."

*Builds on:* M8 positions (link theses to holdings).

*Technical:*
- Integration with separate news aggregator project (API or shared data)
- Thesis model (title, summary, linked_articles, linked_positions, conviction_level)
- Position-thesis linkage (why did I buy/sell this?)
- Thesis review workflow (periodic re-evaluation prompts)

*Components:* penny-core (modules/research), external news aggregator

---

### M10: Tax optimization

*By the end:* `penny tax 2026` → deductible expenses by category, total deductions, suggested tax-loss harvesting candidates. Export-ready for tax prep.

*Why:* Tax prep is annual pain. Deductions get missed throughout the year. Tax-loss harvesting requires portfolio awareness (builds on M8).

*Builds on:* M0 categories (deductible flag), M8 positions (tax-lot tracking).

*Technical:*
- Deductible flag on category model
- Annual summary generator (group deductibles by type)
- Tax lot tracking for investments (cost basis, holding period)
- Harvesting detector (positions with losses, wash sale awareness)

*Components:* penny-core (modules/tax), penny-cli (commands/tax). Depends on M8 for investment tax features.

---

### M11: Debt management

*By the end:* `penny debt plan` → all loans with rates/terms, recommended payoff order (avalanche vs snowball), projected payoff dates, refinance alerts.

*Why:* Suboptimal debt paydown costs thousands over loan lifetime. Avalanche vs snowball is a solved optimization most people don't do.

*Builds on:* M1 account model (extend to loan accounts).

*Technical:*
- Loan model (name, balance, rate, term, minimum_payment)
- Payoff simulator (avalanche strategy, snowball strategy, custom)
- Amortization calculator
- Refinance detection (compare current rate to market rates — manual or API)

*Components:* penny-core (modules/debt), penny-cli (commands/debt)

---

### M12: AI layer

*By the end:* Ask "how much did I spend on Uber this year?" in natural language and get an answer. Proactive alerts for anomalies ("your electric bill is 3x normal"). OCR a receipt photo to extract amount/merchant.

*Why:* Transforms penny from "I query it" to "it advises me." NL interface makes it accessible without memorizing CLI flags.

*Builds on:* M0 transaction data (NL queries); richer with all prior modules.

*Technical:*
- Claude API integration for NL → structured query translation
- Anomaly detection on spending patterns (statistical outliers by category)
- Receipt OCR pipeline (image → text → structured data, via Claude vision or dedicated OCR)
- Proactive notification system (check patterns on schedule via daemon)

*Components:* penny-core (ai/), penny-cli (commands/ask), Claude API. Benefits from penny daemon for scheduled checks.

---

### M13: UI dashboard

*By the end:* Open browser → see net worth over time, spending breakdowns by category/month, all module views (budgets, subscriptions, portfolio, etc.) in one unified dashboard.

*Why:* CLI is powerful for automation but a visual dashboard is where you actually sit down and review your finances. This is "the product."

*Builds on:* all prior modules (visual presentation), penny-cli serve (HTTP API).

*Technical:*
- `penny serve` starts axum HTTP API exposing all penny-core queries as REST endpoints
- utoipa generates OpenAPI spec from Rust types
- React/TS SPA consumes API with auto-generated types (openapi-typescript)
- Charting library (recharts, visx, or similar) for time series and breakdowns
- All module views unified in single UI

*Components:* penny-cli (api/), penny-web/ (React app). Depends on all prior milestones for feature completeness.

## Planning Tiers

Milestones grouped by design dependencies. Within a tier, design docs can be written in parallel — each only needs the designs from prior tiers (not implementations).

### Tier 1 — depends only on M0 (designable now)

| Milestone | What it needs from M0 |
|-----------|----------------------|
| **M1** Multi-source ingestion | Import trait, transaction schema, account model |
| **M2** Receipts & reimbursement | Transaction table (attach metadata via tags) |
| **M3** Split expenses | Transaction table (mark as shared) |
| **M4** Subscription detection | Transaction history (pattern matching) |
| **M7** Budgeting & goals | Categories + spending queries |

### Tier 2 — needs Tier 1 designs

| Milestone | Dependencies |
|-----------|-------------|
| **M5** CC optimization | M0 categories + **M1** accounts (which card was used) |
| **M6** Income & cash flow | M0 transactions + **M4** recurring detection (reuse for bills) |
| **M8** Investing & portfolio | **M1** account model + import trait (extend to brokerages) |
| **M11** Debt management | **M1** account model (extend to loan accounts) |

### Tier 3 — needs Tier 2 designs

| Milestone | Dependencies |
|-----------|-------------|
| **M9** News → investing | **M8** positions (link theses to holdings) |
| **M10** Tax optimization | M0 categories + **M8** positions (tax-lot tracking) |

### Tier 4 — needs broad knowledge of all modules

| Milestone | Dependencies |
|-----------|-------------|
| **M12** AI layer | M0 data minimum, but richer with all module schemas |
| **M13** UI dashboard | All prior milestones (visual presentation of everything) |

### Parallel planning approach

**How:** Branch per milestone, one Claude session per branch, each writes a `docs/mN-design.md` following the m0-design.md structure. Merge all when done.

**Risk:** Later designs may want schema changes to M0 (e.g., M2 might want `receipt_path` on transactions, M4 might want `merchant_normalized`). Mitigation: M0's tags table and module-owned tables handle most extension without touching core schema. Flag any core schema changes for reconciliation at merge time.

**Sequence:** Tier 1 (5 parallel) → reconcile → Tier 2 (4 parallel) → reconcile → Tier 3 → Tier 4.

---

## Open Questions
- News aggregator integration: separate tool feeding data in, or shared system?
- Investing data ingestion: brokerage CSVs? API? Manual?
- Which bank CSV format to support first?
- Category taxonomy: preset list or learn from data?
- Points/miles: fold into CC optimization or separate milestone?
- Insurance/benefits/major purchases: include in roadmap or defer?
- Tauri as alternative to web UI? (desktop app, WebView, single binary — but less portable than web)
