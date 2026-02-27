# M8: Investing & Portfolio

> Status: draft
> Depends on: M1 (account model, import system)
> Blocks: nothing (M9, M10 deferred)

## Goal

Track holdings across brokerages. Import brokerage CSVs. `penny portfolio` shows unified view: allocation, performance, dividends.

## Schema

```sql
CREATE TABLE IF NOT EXISTS holdings (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id),
    ticker TEXT NOT NULL,
    shares TEXT NOT NULL,              -- Decimal
    cost_basis TEXT NOT NULL,          -- Decimal, total cost (not per-share)
    acquired_date TEXT,               -- for tax lot tracking
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(account_id, ticker, acquired_date)
);

CREATE INDEX idx_holdings_ticker ON holdings(ticker);
CREATE INDEX idx_holdings_account ON holdings(account_id);

CREATE TABLE IF NOT EXISTS prices (
    id INTEGER PRIMARY KEY,
    ticker TEXT NOT NULL,
    date TEXT NOT NULL,
    price TEXT NOT NULL,               -- Decimal
    source TEXT DEFAULT 'manual',      -- "manual", "api"
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(ticker, date)
);

CREATE INDEX idx_prices_ticker_date ON prices(ticker, date);

CREATE TABLE IF NOT EXISTS dividends (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id),
    ticker TEXT NOT NULL,
    date TEXT NOT NULL,
    amount TEXT NOT NULL,              -- Decimal
    reinvested INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
```

## Core logic (penny-core)

### Holdings management

```rust
// penny-core/src/modules/investing.rs

pub struct Holding {
    pub id: i64,
    pub account_id: i64,
    pub ticker: String,
    pub shares: Decimal,
    pub cost_basis: Decimal,
    pub acquired_date: Option<NaiveDate>,
}

pub struct Position {
    pub ticker: String,
    pub total_shares: Decimal,
    pub total_cost_basis: Decimal,
    pub avg_cost_per_share: Decimal,
    pub current_price: Option<Decimal>,
    pub current_value: Option<Decimal>,
    pub gain_loss: Option<Decimal>,
    pub gain_loss_pct: Option<f64>,
    pub accounts: Vec<String>,  // which accounts hold this
}

pub struct PortfolioSummary {
    pub positions: Vec<Position>,
    pub total_value: Decimal,
    pub total_cost: Decimal,
    pub total_gain_loss: Decimal,
    pub total_gain_loss_pct: f64,
    pub allocation: Vec<AllocationEntry>,
}

pub struct AllocationEntry {
    pub ticker: String,
    pub value: Decimal,
    pub percent: f64,
}

pub fn add_holding(conn: &Connection, account_id: i64, ticker: &str, shares: Decimal, cost_basis: Decimal, date: Option<NaiveDate>) -> Result<i64, PennyError>
pub fn query_positions(conn: &Connection) -> Result<Vec<Position>, PennyError>
pub fn portfolio_summary(conn: &Connection) -> Result<PortfolioSummary, PennyError>
```

### Price management

```rust
pub fn set_price(conn: &Connection, ticker: &str, date: &str, price: Decimal) -> Result<(), PennyError>
pub fn latest_price(conn: &Connection, ticker: &str) -> Result<Option<Decimal>, PennyError>
pub fn bulk_set_prices(conn: &Connection, prices: &[(String, String, Decimal)]) -> Result<usize, PennyError>
```

Prices are manual for now. Future: API integration (Alpha Vantage, Yahoo Finance).

### Brokerage CSV import

Extend FormatSchema pattern for brokerage data:

```rust
pub struct BrokerageSchema {
    pub name: String,
    pub columns: BrokerageColumnMapping,
    pub date_format: String,
}

pub struct BrokerageColumnMapping {
    pub date: String,
    pub ticker: String,
    pub action: String,        // "buy", "sell", "dividend"
    pub shares: String,
    pub price_per_share: String,
    pub total_amount: String,
}

pub fn parse_brokerage_csv(reader: impl Read, schema: &BrokerageSchema) -> Result<Vec<BrokerageTransaction>, PennyError>

pub struct BrokerageTransaction {
    pub date: NaiveDate,
    pub ticker: String,
    pub action: BrokerageAction,
    pub shares: Decimal,
    pub price: Decimal,
    pub total: Decimal,
}

pub enum BrokerageAction { Buy, Sell, Dividend, Transfer }
```

Built-in schemas: Schwab, Fidelity (user provides samples).

### Dividend tracking

```rust
pub fn record_dividend(conn: &Connection, account_id: i64, ticker: &str, date: NaiveDate, amount: Decimal, reinvested: bool) -> Result<i64, PennyError>
pub fn query_dividends(conn: &Connection, year: Option<i32>) -> Result<Vec<Dividend>, PennyError>
pub fn annual_dividend_income(conn: &Connection, year: i32) -> Result<Decimal, PennyError>
```

## CLI (penny-cli)

### `penny portfolio`

```
Portfolio Summary

Ticker    Shares    Avg Cost    Price     Value        Gain/Loss     Alloc
──────────────────────────────────────────────────────────────────────────
VTI       50.000    $220.00    $245.30   $12,265.00   +$1,265.00    45%
VXUS      100.000    $55.00     $62.10    $6,210.00     +$710.00    23%
BND       80.000     $72.50     $71.80    $5,744.00     -$56.00     21%
AAPL      15.000    $175.00    $198.50    $2,977.50    +$352.50     11%
──────────────────────────────────────────────────────────────────────────
Total                                    $27,196.50   +$2,271.50

Accounts: Schwab Brokerage, Fidelity 401k
```

### `penny portfolio import <file> --format schwab --account "Schwab Brokerage"`

Import brokerage CSV: creates holdings from buy/sell actions.

### `penny price set <ticker> <price> [--date 2026-02-27]`

Manually set current price.

### `penny dividends [--year 2026]`

```
Dividends: 2026

Ticker    Date         Amount     Reinvested
─────────────────────────────────────────────
VTI       2026-01-15    $45.00    Yes
VXUS      2026-01-20    $32.00    No
VTI       2026-04-15    $47.50    Yes
─────────────────────────────────────────────
Total: $124.50
```

## API endpoints

| Method | Path | Response |
|--------|------|----------|
| GET | `/api/portfolio` | `PortfolioSummary` |
| GET | `/api/portfolio/positions` | `Vec<Position>` |
| POST | `/api/portfolio/holdings` | Add holding |
| GET | `/api/portfolio/dividends` | `Vec<Dividend>` |
| PUT | `/api/prices/:ticker` | Set price |

## UI views

- **Portfolio page**: allocation pie chart, positions table, gain/loss bars
- **Performance chart**: portfolio value over time (needs historical prices)
- **Dashboard widget**: total portfolio value + daily change

## Steps

1. [ ] Add holdings table + DB operations + tests
2. [ ] Add prices table + DB operations + tests
3. [ ] Add dividends table + DB operations + tests
4. [ ] Implement position aggregation (group holdings by ticker) + tests
5. [ ] Implement portfolio summary with allocation + tests
6. [ ] Add brokerage CSV schema type + parser + tests
7. [ ] Add built-in Schwab/Fidelity schemas (needs samples)
8. [ ] Add `portfolio` CLI command
9. [ ] Add `portfolio import` CLI command
10. [ ] Add `price set` CLI command
11. [ ] Add `dividends` CLI command
12. [ ] Add API endpoints (when MS is done)
13. [ ] Add UI views (when MS is done)
14. [ ] Integration test: import brokerage CSV → set prices → portfolio summary

## Verification

| Step | Verify |
|------|--------|
| Holdings | Buy/sell correctly updates shares and cost basis |
| Positions | Aggregated across accounts for same ticker |
| Gain/loss | (current_price - avg_cost) * shares, correct sign |
| Allocation | Percentages sum to 100% |
| Dividends | Annual total correct, reinvested flag tracked |
| Brokerage import | Schwab CSV creates correct holdings |

## Open questions

1. Price source: manual only for now. Add API later? Alpha Vantage free tier = 25 calls/day, probably sufficient.
2. Tax lot tracking: FIFO, LIFO, specific lot? Store acquired_date per holding row, let user choose method at query time. Defer detailed tax lot to M10.
3. Crypto: treat same as stocks (ticker = BTC, etc.)? Or separate model? Same model should work.
4. Brokerage samples needed from user.
