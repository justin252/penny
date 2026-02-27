# M7: Budgeting & Goals

> Status: draft
> Depends on: M0 (categories, spending queries)
> Blocks: nothing

## Goal

Set spending budgets per category. Set savings goals with deadlines. Track progress against actuals. `penny budget` shows spend-vs-limit. `penny goals` shows progress toward targets.

## Schema

```sql
CREATE TABLE IF NOT EXISTS budgets (
    id INTEGER PRIMARY KEY,
    category_id INTEGER NOT NULL REFERENCES categories(id),
    period TEXT NOT NULL,             -- "monthly", "weekly", "yearly"
    amount TEXT NOT NULL,             -- limit (Decimal)
    alert_threshold REAL DEFAULT 0.8, -- warn at 80% of budget
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(category_id, period)
);

CREATE TABLE IF NOT EXISTS goals (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,               -- "Trip to Japan"
    target_amount TEXT NOT NULL,      -- Decimal
    current_amount TEXT NOT NULL DEFAULT '0',
    deadline TEXT,                    -- date, optional
    account_id INTEGER REFERENCES accounts(id), -- linked savings account
    status TEXT NOT NULL DEFAULT 'active', -- "active", "completed", "abandoned"
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
```

## Core logic (penny-core)

### Budget tracking

```rust
// penny-core/src/modules/budgets.rs

pub struct Budget {
    pub id: i64,
    pub category_id: i64,
    pub category_path: String,
    pub period: BudgetPeriod,
    pub amount: Decimal,
    pub alert_threshold: f64,
}

pub enum BudgetPeriod { Weekly, Monthly, Yearly }

pub struct BudgetStatus {
    pub budget: Budget,
    pub spent: Decimal,
    pub remaining: Decimal,
    pub percent_used: f64,
    pub over_budget: bool,
    pub alert: bool,  // past threshold but not over
}

pub fn create_budget(conn: &Connection, category_path: &str, period: BudgetPeriod, amount: Decimal) -> Result<i64, PennyError>
pub fn query_budget_status(conn: &Connection, month: Option<&str>) -> Result<Vec<BudgetStatus>, PennyError>
pub fn delete_budget(conn: &Connection, id: i64) -> Result<(), PennyError>
```

`query_budget_status` joins budgets with spending data: for each budget, query actual spend in that category for the current period, compute remaining/percent/alerts.

### Goal tracking

```rust
pub struct Goal {
    pub id: i64,
    pub name: String,
    pub target_amount: Decimal,
    pub current_amount: Decimal,
    pub deadline: Option<NaiveDate>,
    pub account_id: Option<i64>,
    pub status: GoalStatus,
}

pub enum GoalStatus { Active, Completed, Abandoned }

pub struct GoalProgress {
    pub goal: Goal,
    pub percent_complete: f64,
    pub remaining: Decimal,
    pub days_left: Option<i64>,
    pub required_per_month: Option<Decimal>,  // to hit deadline
}

pub fn create_goal(conn: &Connection, name: &str, target: Decimal, deadline: Option<NaiveDate>, account_id: Option<i64>) -> Result<i64, PennyError>
pub fn update_goal_amount(conn: &Connection, id: i64, amount: Decimal) -> Result<(), PennyError>
pub fn query_goals(conn: &Connection, status: Option<&str>) -> Result<Vec<GoalProgress>, PennyError>
```

If goal has a linked account, `current_amount` can auto-sync from account balance. Otherwise manual updates.

## CLI (penny-cli)

### `penny budget set <category> <amount> [--period monthly]`

```
Budget set: Food > Restaurants → $500/month (alert at 80%)
```

### `penny budget`

```
Budget: February 2026

Category                 Budget    Spent     Remaining   Progress
──────────────────────────────────────────────────────────────────
Food > Restaurants      $500.00   $342.50    $157.50     ██████████░░░░  68%
Food > Groceries        $400.00   $287.33    $112.67     ██████████░░░░  72%
Shopping                $200.00   $189.99     $10.01     █████████████░  95% ⚠
Entertainment           $100.00   $124.50    -$24.50     ██████████████ 125% 🔴
──────────────────────────────────────────────────────────────────
Total budgeted: $1,200.00  Spent: $944.32
```

### `penny budget rm <id>`

Remove a budget.

### `penny goal set <name> <amount> [--deadline 2026-06-01] [--account Savings]`

```
Goal set: "Trip to Japan" → $5,000 by June 2026
```

### `penny goals`

```
Goals

Name               Target      Saved      Remaining   Deadline      Pace
──────────────────────────────────────────────────────────────────────────
Trip to Japan     $5,000.00  $2,100.00   $2,900.00   Jun 2026   $966/mo needed
Emergency Fund   $10,000.00  $7,500.00   $2,500.00   –          75% complete
──────────────────────────────────────────────────────────────────────────
```

### `penny goal add <id> <amount>`

Add to goal's current amount.

## API endpoints

| Method | Path | Response |
|--------|------|----------|
| GET | `/api/budgets` | `Vec<BudgetStatus>` |
| POST | `/api/budgets` | Create budget |
| DELETE | `/api/budgets/:id` | Remove budget |
| GET | `/api/goals` | `Vec<GoalProgress>` |
| POST | `/api/goals` | Create goal |
| PATCH | `/api/goals/:id` | Update amount/status |

## UI views

- **Budget page**: progress bars per category, alert badges, monthly trend chart
- **Goals page**: progress toward each goal, pace indicator, deadline countdown
- **Dashboard widget**: budget health summary (how many on track vs over)

## Steps

1. [ ] Add budgets table + DB operations + tests
2. [ ] Implement budget status computation (join with spending) + tests
3. [ ] Add goals table + DB operations + tests
4. [ ] Implement goal progress computation + tests
5. [ ] Add `budget set` CLI command
6. [ ] Add `budget` (status) CLI command
7. [ ] Add `budget rm` CLI command
8. [ ] Add `goal set` CLI command
9. [ ] Add `goals` CLI command
10. [ ] Add `goal add` CLI command
11. [ ] Add API endpoints (when MS is done)
12. [ ] Add UI views (when MS is done)
13. [ ] Integration test: set budget → import → check status

## Verification

| Step | Verify |
|------|--------|
| Budget create | Budget stored, linked to category |
| Budget status | Percent calculated correctly from spending data |
| Alert | Warning shown at 80%, over-budget at 100% |
| Goal create | Goal stored with deadline and optional account |
| Goal progress | Remaining and pace calculations correct |
| Budget rm | Budget removed, no orphan data |

## Open questions

1. "What if" scenario engine: worth it in M7 or defer? Probably defer – adds complexity for marginal value early on.
2. Budget rollover: does unused budget carry to next month? Start without rollover, add later.
3. Goal auto-sync from account balance: how often? On-demand with `penny goals --sync`, or every time goals are queried?
