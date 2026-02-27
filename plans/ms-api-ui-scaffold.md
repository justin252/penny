# MS: API + UI Scaffold

> Status: draft
> Depends on: M1
> Blocks: all subsequent milestones (each adds endpoints + views)

## Goal

Stand up penny-server (axum) and penny-web (React + shadcn/ui). Dashboard with spending donut, balance bars, transaction table. Every later milestone adds its own endpoints and views to this scaffold.

## New crates

### penny-server

```toml
[package]
name = "penny-server"

[dependencies]
penny-core = { path = "../penny-core" }
axum = "0.8"
tokio = { version = "1", features = ["full"] }
rusqlite = { version = "0.32", features = ["bundled"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tower-http = { version = "0.6", features = ["cors", "fs"] }
utoipa = { version = "5", features = ["axum_extras"] }
utoipa-swagger-ui = { version = "8", features = ["axum"] }
rust-embed = "8"
tracing = "0.1"
tracing-subscriber = "0.3"
```

### penny-web

```
penny-web/
├── package.json
├── vite.config.ts       # proxy /api/* to localhost:3001
├── tsconfig.json
├── src/
│   ├── main.tsx
│   ├── App.tsx          # react-router layout
│   ├── api/
│   │   └── client.ts    # fetch wrapper, typed endpoints
│   ├── components/
│   │   ├── ui/          # shadcn components
│   │   ├── SpendingDonut.tsx
│   │   ├── BalanceBars.tsx
│   │   └── TransactionTable.tsx
│   └── pages/
│       ├── Dashboard.tsx
│       └── Transactions.tsx
```

## Architecture

### Server (penny-server)

```rust
// State shared across handlers
struct AppState {
    conn: Mutex<Connection>,
}

// Main
#[tokio::main]
async fn main() {
    let conn = penny_core::db::open(&db_path()).unwrap();
    let state = Arc::new(AppState { conn: Mutex::new(conn) });

    let app = Router::new()
        .nest("/api", api_routes())
        .merge(swagger_ui())
        .fallback(static_handler)  // serve penny-web build
        .with_state(state);

    axum::serve(listener, app).await.unwrap();
}
```

### Async bridge

rusqlite is sync; axum is async. Bridge with `spawn_blocking`:

```rust
async fn handler(State(state): State<Arc<AppState>>) -> Result<Json<T>, ApiError> {
    let conn = state.conn.lock().unwrap();
    let result = tokio::task::spawn_blocking(move || {
        penny_core::db::spending::query_spending(&conn, month, category)
    }).await??;
    Ok(Json(result))
}
```

### API endpoints

| Method | Path | Handler | Response |
|--------|------|---------|----------|
| GET | `/api/accounts` | list accounts | `Vec<Account>` |
| GET | `/api/transactions` | list with filters | `Vec<Transaction>` (paginated) |
| GET | `/api/spending` | spending breakdown | `Vec<SpendingRow>` |
| GET | `/api/spending/monthly` | spending over time | `Vec<MonthlySpending>` |
| GET | `/api/balance` | account balances | `Vec<BalanceRow>` |
| GET | `/api/net-worth` | net worth | `NetWorthResponse` |

Query params for filtering:
- `?month=2026-02` – filter by month
- `?category=Food` – filter by category prefix
- `?account=Amex+Gold` – filter by account
- `?limit=50&offset=0` – pagination

### Response types

```rust
#[derive(Serialize, utoipa::ToSchema)]
struct SpendingResponse {
    rows: Vec<SpendingRow>,
    total: Decimal,
    count: i64,
}

#[derive(Serialize, utoipa::ToSchema)]
struct NetWorthResponse {
    accounts: Vec<BalanceRow>,
    net_worth: Decimal,
}

#[derive(Serialize, utoipa::ToSchema)]
struct TransactionResponse {
    transactions: Vec<Transaction>,
    total_count: i64,
}
```

### Error handling

```rust
struct ApiError(anyhow::Error);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = StatusCode::INTERNAL_SERVER_ERROR;
        let body = Json(json!({ "error": self.0.to_string() }));
        (status, body).into_response()
    }
}
```

### Static file serving

Dev: Vite dev server proxies `/api/*` to penny-server (port 3001).
Prod: penny-server serves built React assets via `rust-embed`.

```rust
#[derive(RustEmbed)]
#[folder = "../penny-web/dist"]
struct Assets;

async fn static_handler(uri: Uri) -> impl IntoResponse {
    let path = uri.path().trim_start_matches('/');
    match Assets::get(path).or_else(|| Assets::get("index.html")) {
        Some(content) => { /* serve with correct content-type */ }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}
```

## UI components

### Dashboard page
- **Spending donut** (recharts `PieChart`) – category breakdown for current month
- **Balance bars** (recharts `BarChart`) – account balances, color-coded by type
- **Recent transactions** – last 10, linked to full table

### Transactions page
- **Table** – sortable columns: date, description, amount, category, account
- **Filters** – month picker, category dropdown, account dropdown
- **Pagination** – 50 per page

### Shared
- **Layout** – sidebar nav (Dashboard, Transactions, future: Subscriptions, Budget, etc.)
- **Theme** – dark mode via shadcn's theme system
- **Number formatting** – consistent $ formatting, red for expenses, green for income

## Steps

1. [ ] Create penny-server crate with Cargo.toml and basic axum setup
2. [ ] Add workspace member to root Cargo.toml
3. [ ] Implement AppState with Mutex<Connection> + spawn_blocking bridge
4. [ ] Add GET /api/accounts endpoint + tests
5. [ ] Add GET /api/transactions endpoint with pagination + tests
6. [ ] Add GET /api/spending endpoint + tests
7. [ ] Add GET /api/balance and /api/net-worth endpoints + tests
8. [ ] Add utoipa OpenAPI spec + swagger UI
9. [ ] Add rust-embed static file serving
10. [ ] Scaffold penny-web with Vite + React + TypeScript
11. [ ] Add shadcn/ui + Tailwind setup
12. [ ] Build API client (typed fetch wrapper)
13. [ ] Build Dashboard page with spending donut + balance bars
14. [ ] Build Transactions page with table + filters + pagination
15. [ ] Add Vite proxy config for dev
16. [ ] Verify full dev workflow: `cargo run -p penny-server` + `cd penny-web && npm run dev`

## Verification

| Step | Verify |
|------|--------|
| Server starts | `cargo run -p penny-server` → listening on port 3001 |
| Endpoints | `curl localhost:3001/api/spending` → JSON response |
| OpenAPI | `curl localhost:3001/swagger-ui/` → rendered spec |
| UI renders | `npm run dev` → dashboard loads with data from API |
| Pagination | Transactions page handles large datasets |
| Static serving | `npm run build` → penny-server serves dist/ at root |

## Open questions

1. Port: 3001 default? Configurable via `--port` flag or `PENNY_PORT` env?
2. Auth: none for now (single-user, localhost only). Add later if needed.
3. Serde for penny-core models: Transaction, Account already derive Serialize? Need to add if not.
