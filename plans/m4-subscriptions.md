# M4: Subscription Detection

> Status: draft
> Depends on: M0 (transaction history)
> Blocks: M6 (income & cash flow reuses recurring detection)

## Goal

Auto-detect recurring charges from transaction history. `penny subscriptions` lists detected subscriptions with total monthly cost. Alerts for zombie subscriptions (charged but never used).

## Schema

```sql
CREATE TABLE IF NOT EXISTS subscriptions (
    id INTEGER PRIMARY KEY,
    merchant TEXT NOT NULL,                -- normalized merchant name
    category_id INTEGER REFERENCES categories(id),
    amount TEXT NOT NULL,                  -- typical charge amount (Decimal)
    frequency TEXT NOT NULL,              -- "monthly", "yearly", "weekly"
    last_seen TEXT NOT NULL,              -- date of most recent charge
    next_expected TEXT,                   -- predicted next charge date
    status TEXT NOT NULL DEFAULT 'active', -- "active", "cancelled", "paused"
    confidence REAL NOT NULL,            -- 0.0–1.0, detection confidence
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX idx_subscriptions_status ON subscriptions(status);
```

## Core logic (penny-core)

### Merchant normalization

```rust
// penny-core/src/modules/subscriptions.rs

/// Normalize merchant strings for grouping
/// "NETFLIX.COM" → "netflix"
/// "NETFLIX INC" → "netflix"
/// "Netflix" → "netflix"
pub fn normalize_merchant(description: &str) -> String
```

Strip common suffixes (INC, LLC, COM, .COM), lowercase, trim whitespace/punctuation.

### Recurring detection algorithm

```rust
pub struct RecurringPattern {
    pub merchant: String,
    pub amounts: Vec<Decimal>,       // historical charge amounts
    pub dates: Vec<NaiveDate>,       // charge dates, sorted
    pub frequency: Frequency,        // detected period
    pub confidence: f64,             // 0.0–1.0
    pub avg_amount: Decimal,
    pub next_expected: Option<NaiveDate>,
}

pub enum Frequency {
    Weekly,
    Monthly,
    Yearly,
}

pub fn detect_recurring(transactions: &[Transaction]) -> Vec<RecurringPattern>
```

Algorithm:
1. Group transactions by `normalize_merchant(description)`
2. For each group with 3+ transactions:
   a. Sort by date
   b. Compute intervals between consecutive charges
   c. Check if intervals cluster around 7 (weekly), 28–31 (monthly), or 360–370 (yearly)
   d. Confidence based on: interval consistency, amount consistency, recency
3. Filter by confidence threshold (default 0.7)

### Confidence scoring

- **Interval consistency**: std deviation of intervals / mean interval. Lower = more confident
- **Amount consistency**: all amounts within 10% of median → high confidence
- **Recency**: last charge within 2x expected interval → active; otherwise possibly cancelled
- **Count**: more data points → higher confidence (3 charges = minimum, 6+ = high)

### Subscription management

```rust
pub fn sync_subscriptions(
    conn: &Connection,
    patterns: &[RecurringPattern],
) -> Result<SyncResult, PennyError>

pub struct SyncResult {
    pub new: usize,
    pub updated: usize,
    pub possibly_cancelled: usize,
}

pub fn query_subscriptions(
    conn: &Connection,
    status: Option<&str>,
) -> Result<Vec<Subscription>, PennyError>

pub fn monthly_recurring_total(subs: &[Subscription]) -> Decimal
```

## CLI (penny-cli)

### `penny subscriptions`

```
Subscriptions (auto-detected)

Service              Amount    Frequency    Next expected    Confidence
─────────────────────────────────────────────────────────────────────────
Netflix              $15.99    monthly      2026-03-15       ●●●●○
Spotify              $10.99    monthly      2026-03-01       ●●●●●
iCloud               $2.99    monthly      2026-03-05       ●●●●●
NYT Digital          $17.00    monthly      2026-03-20       ●●●○○
Adobe CC            $54.99    monthly      2026-03-12       ●●●●○
─────────────────────────────────────────────────────────────────────────
Monthly total: $101.96 (5 active subscriptions)

⚠ Possibly cancelled:
  Hulu  $7.99/mo  last seen 2025-11-15 (104 days ago)
```

### `penny subscriptions --yearly`

Show annualized cost: monthly × 12 + yearly as-is.

### Flags

- `--status active|cancelled|all` – filter by status (default: active)
- `--yearly` – show annualized costs
- `--json` – JSON output

## API endpoints (for MS scaffold)

| Method | Path | Response |
|--------|------|----------|
| GET | `/api/subscriptions` | `Vec<Subscription>` |
| POST | `/api/subscriptions/detect` | Run detection, return `SyncResult` |
| PATCH | `/api/subscriptions/:id` | Update status (mark cancelled, etc.) |

## UI view (added to dashboard after MS)

- Subscription list with status badges
- Monthly/yearly cost summary card
- "Zombie" alert for possibly cancelled subscriptions

## Steps

1. [ ] Add `modules/` directory to penny-core, add `subscriptions` module
2. [ ] Implement merchant normalization + tests
3. [ ] Implement recurring detection algorithm + tests (use synthetic transaction data)
4. [ ] Implement confidence scoring + tests
5. [ ] Add subscriptions table + DB operations + tests
6. [ ] Implement sync logic (patterns → DB) + tests
7. [ ] Add `subscriptions` CLI command
8. [ ] Add API endpoints (when MS is done)
9. [ ] Add UI view (when MS is done)
10. [ ] Integration test: import → detect → list

## Verification

| Step | Verify |
|------|--------|
| Normalization | "NETFLIX.COM", "Netflix Inc" → same key |
| Detection | Monthly Netflix charges detected with high confidence |
| Non-recurring | One-off Amazon purchase not detected as subscription |
| Zombie | Subscription not seen in 3+ months flagged |
| Sync | Re-running detection updates existing, doesn't duplicate |
| Monthly total | Sum correct across all active subscriptions |

## Open questions

1. Merchant normalization: how aggressive? Start simple (lowercase + strip suffixes), iterate based on real data.
2. Should detection run automatically on import, or only on demand (`penny subscriptions --detect`)?
3. Confidence threshold: 0.7 default, configurable?
