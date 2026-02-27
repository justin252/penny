# M3: Split Expenses

> Status: draft
> Depends on: M0 (transactions, tags table)
> Blocks: nothing

## Goal

Mark transactions as shared, assign splits per person. Track running balance per person. `penny splits summary` shows who owes whom.

## Schema

```sql
CREATE TABLE IF NOT EXISTS people (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    venmo_handle TEXT,              -- "@username" for settlement
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS splits (
    id INTEGER PRIMARY KEY,
    transaction_id INTEGER NOT NULL REFERENCES transactions(id),
    person_id INTEGER NOT NULL REFERENCES people(id),
    amount TEXT NOT NULL,           -- what this person owes (Decimal)
    settled INTEGER NOT NULL DEFAULT 0, -- 0 = outstanding, 1 = settled
    settled_at TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(transaction_id, person_id)
);

CREATE INDEX idx_splits_person ON splits(person_id);
CREATE INDEX idx_splits_settled ON splits(settled);
```

## Core logic (penny-core)

### Split operations

```rust
// penny-core/src/modules/splits.rs

pub struct Person {
    pub id: i64,
    pub name: String,
    pub venmo_handle: Option<String>,
}

pub struct Split {
    pub id: i64,
    pub transaction_id: i64,
    pub person_id: i64,
    pub amount: Decimal,
    pub settled: bool,
    pub settled_at: Option<NaiveDate>,
}

pub struct SplitDetail {
    pub split: Split,
    pub person_name: String,
    pub transaction_date: NaiveDate,
    pub transaction_description: String,
    pub transaction_total: Decimal,
}

pub struct PersonBalance {
    pub person: Person,
    pub owed_to_you: Decimal,    -- they owe you
    pub you_owe: Decimal,        -- you owe them
    pub net: Decimal,            -- positive = they owe you
    pub unsettled_count: i64,
}

pub fn ensure_person(conn: &Connection, name: &str, venmo: Option<&str>) -> Result<i64, PennyError>
pub fn split_transaction(conn: &Connection, transaction_id: i64, splits: &[(i64, Decimal)]) -> Result<(), PennyError>
pub fn split_evenly(conn: &Connection, transaction_id: i64, person_ids: &[i64]) -> Result<(), PennyError>
pub fn settle(conn: &Connection, person_id: i64) -> Result<Decimal, PennyError>  // returns settled amount
pub fn query_person_balances(conn: &Connection) -> Result<Vec<PersonBalance>, PennyError>
pub fn query_unsettled_splits(conn: &Connection, person_id: Option<i64>) -> Result<Vec<SplitDetail>, PennyError>
```

### Split logic

`split_evenly`: transaction total / (N people + you). Each person's share = total / (N+1). Your share isn't stored (it's the remainder).

`split_transaction`: explicit amounts per person. Sum of splits must be ≤ transaction amount (remainder is your share).

Add "shared" tag to transaction via tags table.

### Balance computation

For each person, sum unsettled splits where they owe you (their share of your purchases) minus unsettled splits where you owe them (your share of their purchases... but this system only tracks your transactions). So the balance is one-directional: people owe you for splits on your transactions.

To track what you owe others: would need to import their transactions or add manual entries. Defer to future iteration.

## CLI (penny-cli)

### `penny split <transaction_id> --with alice,bob [--amounts 15.00,20.00]`

```
Split transaction #42 ($45.00 "Dinner at Nobu"):
  Alice: $15.00
  Bob:   $15.00
  You:   $15.00
```

Without `--amounts`, splits evenly.

### `penny splits summary`

```
Split Balances

Person       Owed to you    Unsettled items
────────────────────────────────────────────
Alice          $45.00             3
Bob            $12.50             1
────────────────────────────────────────────
Total          $57.50             4
```

### `penny splits detail [--person alice]`

```
Unsettled splits with Alice:

  2026-02-15  $15.00  "Dinner at Nobu" (your total: $45.00, split 3 ways)
  2026-02-10  $20.00  "Concert tickets" (your total: $40.00, Alice's share)
  2026-01-28  $10.00  "Uber" (your total: $30.00, split 3 ways)

Total: Alice owes you $45.00
```

### `penny settle <person>`

```
Settled all splits with Alice: $45.00
Send Venmo request to @alice-v? (not automated, just a reminder)
```

## API endpoints

| Method | Path | Response |
|--------|------|----------|
| GET | `/api/splits/summary` | `Vec<PersonBalance>` |
| GET | `/api/splits` | `Vec<SplitDetail>` |
| POST | `/api/splits` | Create split |
| POST | `/api/splits/settle/:person_id` | Settle all splits with person |
| GET | `/api/people` | `Vec<Person>` |
| POST | `/api/people` | Create person |

## UI views

- **Splits dashboard**: summary card per person (name, amount owed, settle button)
- **Detail view**: unsettled transactions per person
- **Settlement history**: settled splits with dates

## Steps

1. [ ] Add people table + DB operations + tests
2. [ ] Add splits table + DB operations + tests
3. [ ] Implement split_evenly + split_transaction + tests
4. [ ] Implement balance computation + tests
5. [ ] Implement settle + tests
6. [ ] Add tags integration ("shared" tag) + tests
7. [ ] Add `split` CLI command
8. [ ] Add `splits summary` CLI command
9. [ ] Add `splits detail` CLI command
10. [ ] Add `settle` CLI command
11. [ ] Add API endpoints (when MS is done)
12. [ ] Add UI view (when MS is done)
13. [ ] Integration test: import → split → summary → settle → summary

## Verification

| Step | Verify |
|------|--------|
| Even split | $45 / 3 people = $15 each |
| Custom split | Amounts sum ≤ transaction total |
| Balance | Running total correct across multiple splits |
| Settle | All unsettled splits marked, balance zeroed |
| Tags | "shared" tag added to split transactions |
| Idempotent | Can't split same transaction with same person twice |

## Open questions

1. Bidirectional tracking: right now only tracks "they owe you." Add manual "you owe X" entries later?
2. Venmo/payment integration: just show handle as reminder, or actually link to Venmo deeplink?
3. Partial settlement: settle individual splits, or always settle all with a person? Start with all, add individual later if needed.
