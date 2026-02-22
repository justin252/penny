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
- **Language:** Rust — learning goal + single-binary distribution
- **Storage:** SQLite — embedded, zero-config, portable
- **Interfaces:** CLI first, web UI later, AI integrations throughout
- **Pattern:** core library crate + CLI binary crate + module crates

## Milestones

### M0: Automated expense ledger (core)
- Import CSV from bank/cards → SQLite
- Auto-categorize (rules-based)
- CLI: `penny import`, `penny spending`, `penny balance`
- **Win:** no more manual expense tracking

### M1: Multi-source ingestion
- Multiple bank/card CSV formats
- Dedup across sources
- Account balances, net worth view
- **Win:** all finances in one place

### M2: Receipts + reimbursement
- Flag transactions as reimbursable, attach receipt
- Track who owes (company/Expensify, friend/Venmo)
- Status: pending → submitted → reimbursed
- **Win:** never miss a reimbursement

### M3: Split expenses + settlement
- Shared transactions, per-person splits
- Running balance per person
- Generate Venmo request amounts
- **Win:** timely settlements

### M4: Subscription detection
- Pattern-match recurring from transaction history
- Total recurring spend, trial alerts, zombie detection
- **Win:** no forgotten trials

### M5: CC optimization
- Reward rates per card per category
- "Should've used card X" signals
- Sign-up bonus progress tracking
- **Win:** maximize rewards passively

### M6: Income + cash flow
- Income tracking, bill due dates
- Cash flow forecasting
- **Win:** "will I be short this month?"

### M7: Budgeting + goals
- Category budget limits + alerts
- Savings targets, "what if" scenarios
- **Win:** intentional spending

### M8: Investing + portfolio
- Holdings across brokerages
- Asset allocation, performance, dividends
- **Win:** portfolio visibility

### M9: News → investing pipeline
- Connect to news aggregator project
- Route article → thesis → position tracking
- **Win:** information → action

### M10: Tax optimization
- Deductible category flags, year-end summary
- Tax lot optimization for investments
- **Win:** easy tax time

### M11: Debt management
- Loan tracking, payoff strategies
- Refinance detection
- **Win:** optimal debt paydown

### M12: AI layer
- NL queries ("how much on Uber this year?")
- Anomaly detection, proactive advice
- Receipt OCR
- **Win:** finance assistant, not just tracker

### M13: UI dashboard
- Web interface, net worth over time, spending breakdowns
- All module views unified
- **Win:** the full product

## Open Questions
- News aggregator integration: separate tool feeding data in, or shared system?
- Investing data ingestion: brokerage CSVs? API? Manual?
- Which bank CSV format to support first?
- Category taxonomy: preset list or learn from data?
- Points/miles: fold into CC optimization or separate milestone?
- Insurance/benefits/major purchases: include in roadmap or defer?
