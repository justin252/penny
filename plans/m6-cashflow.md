# M6: Income & Cash Flow

> Status: draft
> Depends on: M4 (recurring detection algorithm reused for bills)
> Blocks: nothing

## Goal

Detect income from transactions. Forecast upcoming bills using M4's recurring detection. Project cash flow. `penny cashflow` shows income vs expenses with upcoming projections.

## Schema

```sql
CREATE TABLE IF NOT EXISTS income_sources (
    id INTEGER PRIMARY KEY,
    merchant TEXT NOT NULL,              -- normalized: "employer name"
    account_id INTEGER REFERENCES accounts(id),
    amount TEXT NOT NULL,                -- typical deposit (Decimal)
    frequency TEXT NOT NULL,             -- "biweekly", "monthly", "semimonthly"
    last_seen TEXT NOT NULL,
    next_expected TEXT,
    confidence REAL NOT NULL,
    status TEXT NOT NULL DEFAULT 'active',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS cashflow_events (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,                  -- "Rent", "Paycheck"
    event_type TEXT NOT NULL,            -- "income", "expense"
    amount TEXT NOT NULL,                -- Decimal
    frequency TEXT NOT NULL,             -- "monthly", "biweekly", etc.
    next_date TEXT NOT NULL,
    source_id INTEGER,                  -- FK to income_sources or subscriptions
    source_type TEXT,                   -- "income", "subscription", "manual"
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
```

## Core logic (penny-core)

### Income detection

Reuse M4's recurring detection but for positive amounts (deposits):

```rust
// penny-core/src/modules/cashflow.rs

pub struct IncomeSource {
    pub id: i64,
    pub merchant: String,
    pub account_id: Option<i64>,
    pub amount: Decimal,
    pub frequency: Frequency,  // reuse from M4
    pub last_seen: NaiveDate,
    pub next_expected: Option<NaiveDate>,
    pub confidence: f64,
    pub status: String,
}

/// Detect income by running recurring detection on positive-amount transactions
pub fn detect_income(conn: &Connection) -> Result<Vec<RecurringPattern>, PennyError>

/// Sync detected income to income_sources table
pub fn sync_income(conn: &Connection, patterns: &[RecurringPattern]) -> Result<SyncResult, PennyError>
```

Income detection differences from subscription detection:
- Filter to positive amounts (deposits)
- Biweekly frequency common (13–15 day intervals)
- Semimonthly (1st and 15th) also common
- Higher amount threshold (ignore small refunds/transfers)

### Cash flow projection

```rust
pub struct CashFlowProjection {
    pub period: String,                  -- "2026-03", "2026-03-W1"
    pub expected_income: Decimal,
    pub expected_expenses: Decimal,
    pub net: Decimal,
    pub events: Vec<CashFlowEvent>,
}

pub struct CashFlowEvent {
    pub date: NaiveDate,
    pub name: String,
    pub event_type: String,             -- "income" or "expense"
    pub amount: Decimal,
}

/// Build projection for next N months
/// Combines: income_sources + subscriptions (from M4) + manual events
pub fn project_cashflow(
    conn: &Connection,
    months_ahead: u32,
) -> Result<Vec<CashFlowProjection>, PennyError>

/// Current month actuals vs projection
pub fn cashflow_status(
    conn: &Connection,
    month: &str,
) -> Result<CashFlowStatus, PennyError>

pub struct CashFlowStatus {
    pub income_expected: Decimal,
    pub income_actual: Decimal,
    pub expenses_expected: Decimal,
    pub expenses_actual: Decimal,
    pub surplus: Decimal,
    pub upcoming_this_month: Vec<CashFlowEvent>,
}
```

### Bill clustering warning

Detect weeks where multiple large bills hit:

```rust
pub struct CashFlowWarning {
    pub week_start: NaiveDate,
    pub total_outflow: Decimal,
    pub events: Vec<CashFlowEvent>,
    pub message: String,  // "Rent + insurance + car payment hit same week"
}

pub fn detect_cash_crunches(
    projection: &[CashFlowProjection],
    threshold: Decimal,
) -> Vec<CashFlowWarning>
```

## CLI (penny-cli)

### `penny cashflow [--months 3]`

```
Cash Flow: March 2026

Expected Income:
  Paycheck (biweekly)        $3,200.00  Mar 1, Mar 15
  Freelance (monthly)          $500.00  Mar 20

Expected Expenses:
  Rent                       $2,100.00  Mar 1
  Subscriptions (5)            $101.96  various
  Utilities (est.)             $180.00  Mar 15
  Car payment                  $350.00  Mar 5

Summary:
  Income:    $6,900.00
  Expenses:  $2,731.96
  Surplus:   $4,168.04

⚠ Cash crunch: Mar 1 – rent ($2,100) + car payment ($350) + paycheck ($3,200)
   Net that week: +$750.00
```

### `penny income`

```
Detected Income Sources

Source                Amount     Frequency    Next expected    Confidence
────────────────────────────────────────────────────────────────────────────
Acme Corp           $3,200.00   biweekly     2026-03-01       ●●●●●
Freelance Client      $500.00   monthly      2026-03-20       ●●●○○
────────────────────────────────────────────────────────────────────────────
Monthly income (est.): $7,400.00
```

## API endpoints

| Method | Path | Response |
|--------|------|----------|
| GET | `/api/cashflow` | `Vec<CashFlowProjection>` |
| GET | `/api/cashflow/status` | `CashFlowStatus` |
| GET | `/api/income` | `Vec<IncomeSource>` |
| POST | `/api/income/detect` | Run detection |
| POST | `/api/cashflow/events` | Add manual event |

## UI views

- **Cash flow chart**: stacked bar chart – income vs expenses per month, with projection line
- **Upcoming events**: timeline view of next 30 days
- **Warning badges**: cash crunch alerts on dashboard

## Steps

1. [ ] Add income_sources table + DB operations + tests
2. [ ] Implement income detection (reuse M4 recurring algo for deposits) + tests
3. [ ] Add cashflow_events table + DB operations + tests
4. [ ] Implement cash flow projection (combine income + subscriptions + manual) + tests
5. [ ] Implement cash crunch detection + tests
6. [ ] Implement cashflow status (actuals vs projected) + tests
7. [ ] Add `income` CLI command
8. [ ] Add `cashflow` CLI command
9. [ ] Add API endpoints (when MS is done)
10. [ ] Add UI views (when MS is done)
11. [ ] Integration test: import → detect income → detect subs → project → warnings

## Verification

| Step | Verify |
|------|--------|
| Income detection | Biweekly paychecks detected, small refunds ignored |
| Projection | Next 3 months projected with correct frequencies |
| Cash crunch | Week with rent + car payment flagged |
| Status | Actuals vs projected for current month |
| M4 reuse | Subscription expenses included in projection |

## Open questions

1. Biweekly vs semimonthly detection: interval analysis should distinguish 14-day pattern from 1st-and-15th pattern.
2. Transfer detection: large movements between own accounts shouldn't count as income. Filter by account_type? Or by matching opposing transaction?
3. Manual events: for irregular but known expenses (annual insurance, quarterly taxes). CRUD via CLI.
