use chrono::NaiveDate;
use rust_decimal::Decimal;

/// Raw transaction from CSV parsing, before DB insertion.
#[derive(Debug)]
pub struct RawTransaction {
    pub date: NaiveDate,
    pub amount: Decimal,
    pub description: String,
    /// Raw classification from bank CSV (e.g. "Restaurant-Bar & Café"). Preserved for rewards/points analysis.
    pub bank_category: Option<String>,
    /// Bank transaction ID for stronger dedup when available.
    pub reference: Option<String>,
}

/// Transaction stored in the database.
#[derive(Debug)]
pub struct Transaction {
    pub id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub amount: Decimal,
    pub description: String,
    pub bank_category: Option<String>,
    /// Penny's own category, mapped from bank_category or config rules.
    pub category_id: Option<i64>,
    pub notes: Option<String>,
    /// SHA256(account_id|date|amount|description|sequence) — deterministic dedup across re-imports.
    pub import_hash: String,
}
