# M2: Receipts & Reimbursement

> Status: draft
> Depends on: M0 (transactions, tags table)
> Blocks: nothing

## Goal

Flag transactions as reimbursable, attach receipt files, track submission status. `penny reimburse status` shows total owed, broken down by status.

## Schema

```sql
CREATE TABLE IF NOT EXISTS reimbursements (
    id INTEGER PRIMARY KEY,
    transaction_id INTEGER NOT NULL REFERENCES transactions(id),
    receipt_path TEXT,                    -- local file path to receipt image/PDF
    owed_by TEXT NOT NULL,               -- "employer", "insurance", etc.
    status TEXT NOT NULL DEFAULT 'flagged', -- "flagged", "submitted", "reimbursed"
    submitted_at TEXT,
    reimbursed_at TEXT,
    notes TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(transaction_id)               -- one reimbursement per transaction
);

CREATE INDEX idx_reimbursements_status ON reimbursements(status);
```

Receipt files stored in `~/.local/share/penny/receipts/`. Path in DB is relative to this dir.

## Core logic (penny-core)

### Reimbursement lifecycle

```rust
// penny-core/src/modules/receipts.rs

pub struct Reimbursement {
    pub id: i64,
    pub transaction_id: i64,
    pub receipt_path: Option<String>,
    pub owed_by: String,
    pub status: ReimbursementStatus,
    pub submitted_at: Option<NaiveDate>,
    pub reimbursed_at: Option<NaiveDate>,
    pub notes: Option<String>,
}

pub enum ReimbursementStatus {
    Flagged,
    Submitted,
    Reimbursed,
}

pub fn flag_transaction(conn: &Connection, transaction_id: i64, owed_by: &str) -> Result<i64, PennyError>
pub fn attach_receipt(conn: &Connection, reimbursement_id: i64, path: &str) -> Result<(), PennyError>
pub fn submit(conn: &Connection, reimbursement_id: i64) -> Result<(), PennyError>
pub fn mark_reimbursed(conn: &Connection, reimbursement_id: i64) -> Result<(), PennyError>

pub fn query_reimbursements(conn: &Connection, status: Option<&str>) -> Result<Vec<ReimbursementDetail>, PennyError>
pub fn reimbursement_summary(conn: &Connection) -> Result<ReimbursementSummary, PennyError>
```

### ReimbursementDetail (joined with transaction)

```rust
pub struct ReimbursementDetail {
    pub reimbursement: Reimbursement,
    pub transaction_date: NaiveDate,
    pub transaction_amount: Decimal,
    pub transaction_description: String,
    pub account_name: String,
}

pub struct ReimbursementSummary {
    pub flagged_total: Decimal,
    pub flagged_count: i64,
    pub submitted_total: Decimal,
    pub submitted_count: i64,
    pub reimbursed_total: Decimal,
    pub reimbursed_count: i64,
}
```

### Tags integration

When a transaction is flagged for reimbursement, add "reimbursable" tag via existing tags table. This lets spending queries optionally exclude reimbursable expenses.

## CLI (penny-cli)

### `penny reimburse flag <transaction_id> --owed-by employer [--receipt path/to/receipt.pdf]`

```
Flagged transaction #42 ($87.33 "Office Supplies") for reimbursement from employer.
Receipt attached: receipt-42.pdf
```

### `penny reimburse submit <id>`

```
Marked reimbursement #1 as submitted ($87.33 "Office Supplies").
```

### `penny reimburse done <id>`

```
Marked reimbursement #1 as reimbursed ($87.33 "Office Supplies").
```

### `penny reimburse status`

```
Reimbursement Status

Flagged (not yet submitted):
  #3  2026-02-10  $45.00  "Uber to office"        employer
  #5  2026-02-18  $23.50  "Team lunch (my share)"  employer

Submitted (awaiting reimbursement):
  #1  2026-01-28  $87.33  "Office Supplies"        employer  📎

Summary:
  Flagged:     $68.50 (2 items) – submit these!
  Submitted:   $87.33 (1 item)  – waiting
  Total owed:  $155.83
```

### `penny reimburse list [--status flagged|submitted|reimbursed|all]`

Full list with filters.

## API endpoints

| Method | Path | Response |
|--------|------|----------|
| GET | `/api/reimbursements` | `Vec<ReimbursementDetail>` |
| GET | `/api/reimbursements/summary` | `ReimbursementSummary` |
| POST | `/api/reimbursements` | Flag transaction |
| PATCH | `/api/reimbursements/:id` | Update status |
| POST | `/api/reimbursements/:id/receipt` | Upload receipt file |

## UI views

- **Reimbursement dashboard**: summary card (flagged/submitted/total owed)
- **List view**: table with status badges, receipt indicators
- **Status transitions**: buttons to submit / mark reimbursed

## Steps

1. [ ] Add reimbursements table + DB operations + tests
2. [ ] Implement flag/submit/reimburse lifecycle + tests
3. [ ] Implement receipt file management (copy to data dir) + tests
4. [ ] Add tags integration (add "reimbursable" tag on flag) + tests
5. [ ] Implement query with transaction join + tests
6. [ ] Implement summary query + tests
7. [ ] Add `reimburse flag` CLI command
8. [ ] Add `reimburse submit` / `reimburse done` CLI commands
9. [ ] Add `reimburse status` CLI command
10. [ ] Add API endpoints (when MS is done)
11. [ ] Add UI view (when MS is done)
12. [ ] Integration test: import → flag → submit → reimburse → status

## Verification

| Step | Verify |
|------|--------|
| Flag | Transaction marked, tag added |
| Receipt | File copied to data dir, path stored |
| Submit | Status transitions correctly, timestamp set |
| Status | Summary totals match, grouped by status |
| Idempotent | Can't flag same transaction twice |
| Spending | `penny spending` can optionally exclude reimbursable |

## Open questions

1. Transaction ID in CLI: user-facing IDs are just DB row IDs. Fine for now, but could add search by description/date to find transactions.
2. Receipt file format: accept any file? Or validate image/PDF? Start with any file.
3. Spending exclusion: `penny spending --exclude-reimbursable`? Or always show, with annotation?
