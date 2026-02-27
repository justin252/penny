# M5: Credit Card Optimization

> Status: draft
> Depends on: M1 (accounts, multi-source import)
> Blocks: nothing

## Goal

Track credit card reward structures. Show which card is optimal per category. Report opportunity cost of using wrong card. Track sign-up bonus progress.

## Schema

```sql
CREATE TABLE IF NOT EXISTS card_rewards (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id),
    category_pattern TEXT NOT NULL,     -- category prefix match: "Food > Restaurants", "Food", "*"
    reward_rate REAL NOT NULL,          -- multiplier: 4.0 = 4x points, 0.03 = 3% cashback
    reward_type TEXT NOT NULL,          -- "points", "cashback", "miles"
    points_value REAL DEFAULT 0.01,    -- estimated $/point for comparison (cashback = 1.0)
    effective_rate REAL GENERATED ALWAYS AS (reward_rate * points_value) STORED,
    valid_from TEXT,                    -- seasonal/rotating category start
    valid_until TEXT,                   -- seasonal/rotating category end
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX idx_card_rewards_account ON card_rewards(account_id);

CREATE TABLE IF NOT EXISTS signup_bonuses (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id),
    spend_target TEXT NOT NULL,         -- Decimal: spend $4000
    period_months INTEGER NOT NULL,     -- within 3 months
    start_date TEXT NOT NULL,           -- when clock started
    bonus_value TEXT NOT NULL,          -- Decimal: $750 value
    status TEXT NOT NULL DEFAULT 'active', -- "active", "met", "missed"
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
```

## Core logic (penny-core)

### Reward matching

```rust
// penny-core/src/modules/cards.rs

pub struct CardReward {
    pub id: i64,
    pub account_id: i64,
    pub category_pattern: String,
    pub reward_rate: f64,
    pub reward_type: String,
    pub points_value: f64,
    pub effective_rate: f64,
    pub valid_from: Option<NaiveDate>,
    pub valid_until: Option<NaiveDate>,
}

pub struct CardRecommendation {
    pub category: String,
    pub best_card: String,           -- account name
    pub best_rate: f64,              -- effective rate
    pub current_card: Option<String>, -- what you actually used
    pub current_rate: f64,
    pub opportunity_cost: Decimal,   -- money left on table
    pub transaction_count: i64,
}

/// Find the best card for a category on a given date
pub fn best_card_for_category(
    conn: &Connection,
    category: &str,
    date: NaiveDate,
) -> Result<Option<(i64, f64)>, PennyError>

/// Compute opportunity cost report for a time period
pub fn opportunity_report(
    conn: &Connection,
    month: Option<&str>,
) -> Result<Vec<CardRecommendation>, PennyError>
```

Category matching: longest prefix wins. "Food > Restaurants" beats "Food" beats "*".

### Sign-up bonus tracking

```rust
pub struct SignupBonus {
    pub id: i64,
    pub account_id: i64,
    pub account_name: String,
    pub spend_target: Decimal,
    pub period_months: i64,
    pub start_date: NaiveDate,
    pub deadline: NaiveDate,
    pub bonus_value: Decimal,
    pub spent_so_far: Decimal,
    pub remaining: Decimal,
    pub days_left: i64,
    pub on_track: bool,
    pub status: String,
}

pub fn track_signup_bonuses(conn: &Connection) -> Result<Vec<SignupBonus>, PennyError>
pub fn add_signup_bonus(conn: &Connection, account_id: i64, target: Decimal, months: i64, start: NaiveDate, value: Decimal) -> Result<i64, PennyError>
```

Spent so far: sum of transaction amounts on this account since start_date.

## CLI (penny-cli)

### `penny cards setup <account> --rewards "Food>Restaurants:4x:points, Groceries:4x:points, *:1x:points" --points-value 0.02`

Config-style setup of reward structure for a card.

### `penny cards report [--month 2026-02]`

```
Card Optimization Report: February 2026

Category                Used           Best Card        Opportunity Cost
────────────────────────────────────────────────────────────────────────
Food > Restaurants     Chase Sapphire  Amex Gold (4x)         $12.40
Food > Groceries       Chase Sapphire  Amex Gold (4x)          $8.20
Travel                 Amex Gold       Chase Sapphire (5x)     $6.50
Shopping               Amex Gold       Chase Freedom (5x*)     $4.10
────────────────────────────────────────────────────────────────────────
Total opportunity cost: $31.20

* rotating category (active Jan-Mar 2026)
```

### `penny cards bonus`

```
Sign-up Bonus Progress

Card               Target      Spent       Remaining   Deadline      Status
──────────────────────────────────────────────────────────────────────────────
Chase Sapphire    $4,000.00   $2,850.00    $1,150.00   Mar 15        On track
Amex Gold         $6,000.00   $1,200.00    $4,800.00   Apr 30        ⚠ Behind
──────────────────────────────────────────────────────────────────────────────
```

## API endpoints

| Method | Path | Response |
|--------|------|----------|
| GET | `/api/cards/report` | `Vec<CardRecommendation>` |
| GET | `/api/cards/bonuses` | `Vec<SignupBonus>` |
| POST | `/api/cards/rewards` | Add reward structure |
| POST | `/api/cards/bonus` | Add signup bonus |

## Steps

1. [ ] Add card_rewards table + DB operations + tests
2. [ ] Implement category-to-reward matching (longest prefix) + tests
3. [ ] Implement opportunity cost calculation + tests
4. [ ] Add signup_bonuses table + DB operations + tests
5. [ ] Implement bonus progress tracking + tests
6. [ ] Add `cards setup` CLI command
7. [ ] Add `cards report` CLI command
8. [ ] Add `cards bonus` CLI command
9. [ ] Add API endpoints (when MS is done)
10. [ ] Add UI view (when MS is done)
11. [ ] Integration test: setup rewards → import → report

## Verification

| Step | Verify |
|------|--------|
| Reward match | Longest prefix wins; "*" is fallback |
| Seasonal | Rotating categories respect valid_from/valid_until |
| Opportunity cost | Correct delta between actual and optimal reward |
| Bonus tracking | Spend accumulated correctly from transactions |
| Behind/on track | Pace calculated against deadline |

## Open questions

1. Reward setup UX: CLI string parsing is awkward. Config file section for card rewards? e.g. `[[cards.amex_gold.rewards]]`
2. Points valuation: user-provided $/point, or use common estimates? Start user-provided, could add presets later.
3. Rotating categories: how to handle? Valid_from/valid_until on reward rows. User updates manually each quarter.
