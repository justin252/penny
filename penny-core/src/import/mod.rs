pub mod formats;

use std::collections::HashMap;
use std::io::Read;

use chrono::NaiveDate;
use rusqlite::Connection;
use rust_decimal::Decimal;
use sha2::{Digest, Sha256};

use crate::categorize::categorize;
use crate::config::CategorizeRule;
use crate::db;
use crate::error::PennyError;
use crate::models::transaction::RawTransaction;

#[derive(Debug, Clone)]
pub struct FormatSchema {
    pub name: String,
    pub columns: ColumnMapping,
    pub date_format: String,
    pub amount_sign: AmountSign,
    pub category_mapping: Vec<CategoryMap>,
}

#[derive(Debug, Clone)]
pub struct ColumnMapping {
    pub date: String,
    pub amount: String,
    pub description: String,
    pub category: Option<String>,
    pub reference: Option<String>,
    pub credit: Option<String>,
    pub balance: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AmountSign {
    Standard,
    FlipSign,
    SplitColumns,
}

#[derive(Debug, Clone)]
pub struct CategoryMap {
    pub pattern: String,
    pub category: String,
    pub subcategory_delimiter: Option<String>,
}

#[derive(Debug)]
pub struct ParseResult {
    pub transactions: Vec<RawTransaction>,
    pub ending_balance: Option<Decimal>,
}

pub fn parse_csv(reader: impl Read, schema: &FormatSchema) -> Result<ParseResult, PennyError> {
    let mut csv_reader = csv::ReaderBuilder::new().flexible(true).from_reader(reader);

    // Preamble skipping: if headers don't contain expected date column,
    // scan rows until we find one that does.
    let raw_headers = csv_reader
        .headers()
        .map_err(|e| PennyError::Import(format!("failed to read CSV headers: {e}")))?
        .clone();

    let (headers, preamble_records) = if raw_headers.iter().any(|h| h == schema.columns.date) {
        (raw_headers, vec![])
    } else {
        skip_preamble(&mut csv_reader, &schema.columns.date)?
    };

    let date_idx = find_column(&headers, &schema.columns.date)?;
    let amount_idx = find_column(&headers, &schema.columns.amount)?;
    let desc_idx = find_column(&headers, &schema.columns.description)?;
    let category_idx = schema
        .columns
        .category
        .as_ref()
        .map(|c| find_column(&headers, c))
        .transpose()?;
    let reference_idx = schema
        .columns
        .reference
        .as_ref()
        .map(|c| find_column(&headers, c))
        .transpose()?;
    let credit_idx = schema
        .columns
        .credit
        .as_ref()
        .map(|c| find_column(&headers, c))
        .transpose()?;
    let balance_idx = schema
        .columns
        .balance
        .as_ref()
        .map(|c| find_column(&headers, c))
        .transpose()?;

    let mut transactions = Vec::new();
    let mut last_balance: Option<Decimal> = None;

    // Process any records that came after the real header row during preamble skip
    let records_iter: Box<dyn Iterator<Item = Result<csv::StringRecord, csv::Error>>> =
        if preamble_records.is_empty() {
            Box::new(csv_reader.records())
        } else {
            Box::new(
                preamble_records
                    .into_iter()
                    .map(Ok)
                    .chain(csv_reader.records()),
            )
        };

    for (row_num, result) in records_iter.enumerate() {
        let record = result
            .map_err(|e| PennyError::Import(format!("failed to read row {}: {e}", row_num + 2)))?;

        let date_str = record.get(date_idx).ok_or_else(|| {
            PennyError::Import(format!("row {}: missing date column", row_num + 2))
        })?;
        let date =
            NaiveDate::parse_from_str(date_str.trim(), &schema.date_format).map_err(|e| {
                PennyError::Import(format!(
                    "row {}: can't parse date '{}': {e}",
                    row_num + 2,
                    date_str
                ))
            })?;

        let mut amount = match schema.amount_sign {
            AmountSign::SplitColumns => {
                parse_split_amount(&record, amount_idx, credit_idx, row_num + 2)?
            }
            _ => {
                let amount_str = record.get(amount_idx).ok_or_else(|| {
                    PennyError::Import(format!("row {}: missing amount column", row_num + 2))
                })?;
                amount_str.parse::<Decimal>().map_err(|e| {
                    PennyError::Import(format!(
                        "row {}: can't parse amount '{}': {e}",
                        row_num + 2,
                        amount_str
                    ))
                })?
            }
        };

        if schema.amount_sign == AmountSign::FlipSign {
            amount = -amount;
        }

        let description = record
            .get(desc_idx)
            .ok_or_else(|| {
                PennyError::Import(format!("row {}: missing description column", row_num + 2))
            })?
            .to_string();

        let bank_category = category_idx
            .and_then(|idx| record.get(idx))
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        let reference = reference_idx
            .and_then(|idx| record.get(idx))
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        // Extract balance column value
        if let Some(bal_idx) = balance_idx {
            if let Some(bal_str) = record.get(bal_idx) {
                let bal_str = bal_str.trim();
                if !bal_str.is_empty() {
                    if let Ok(bal) = bal_str.parse::<Decimal>() {
                        last_balance = Some(bal);
                    }
                }
            }
        }

        transactions.push(RawTransaction {
            date,
            amount,
            description,
            bank_category,
            reference,
        });
    }

    Ok(ParseResult {
        transactions,
        ending_balance: last_balance,
    })
}

/// Parse amount from split debit/credit columns.
/// Debit column value is negated; credit column value is positive.
fn parse_split_amount(
    record: &csv::StringRecord,
    debit_idx: usize,
    credit_idx: Option<usize>,
    row_num: usize,
) -> Result<Decimal, PennyError> {
    let debit_str = record.get(debit_idx).map(|s| s.trim()).unwrap_or("");
    let credit_str = credit_idx
        .and_then(|idx| record.get(idx))
        .map(|s| s.trim())
        .unwrap_or("");

    if !debit_str.is_empty() {
        let debit: Decimal = debit_str.parse().map_err(|e| {
            PennyError::Import(format!(
                "row {row_num}: can't parse debit amount '{debit_str}': {e}"
            ))
        })?;
        Ok(-debit)
    } else if !credit_str.is_empty() {
        let credit: Decimal = credit_str.parse().map_err(|e| {
            PennyError::Import(format!(
                "row {row_num}: can't parse credit amount '{credit_str}': {e}"
            ))
        })?;
        Ok(credit)
    } else {
        Err(PennyError::Import(format!(
            "row {row_num}: both debit and credit columns are empty"
        )))
    }
}

/// Scan rows until we find one matching expected column headers.
fn skip_preamble(
    reader: &mut csv::Reader<impl Read>,
    expected_header: &str,
) -> Result<(csv::StringRecord, Vec<csv::StringRecord>), PennyError> {
    let data_records = Vec::new();
    for result in reader.records() {
        let record =
            result.map_err(|e| PennyError::Import(format!("failed reading preamble: {e}")))?;
        if record.iter().any(|field| field == expected_header) {
            // This row is the real header
            let headers = record;
            // Remaining records from the csv reader are data rows; collect them
            // Actually we return the headers and let the caller continue reading
            // But we need to collect any records that came in the same batch
            // The caller will chain the csv_reader.records() after this
            return Ok((headers, data_records));
        }
        // Skip preamble row (but don't accumulate; these are junk)
    }
    Err(PennyError::Import(format!(
        "couldn't find header row containing '{expected_header}' — is this the right format?"
    )))
}

#[derive(Debug)]
pub struct ImportResult {
    pub imported: usize,
    pub skipped: usize,
    pub uncategorized: usize,
    pub date_range: Option<(NaiveDate, NaiveDate)>,
}

/// Import transactions from parsed CSV data into the database.
pub fn import_transactions(
    conn: &Connection,
    transactions: &[RawTransaction],
    account_id: i64,
    config_rules: &[CategorizeRule],
    schema: &FormatSchema,
) -> Result<ImportResult, PennyError> {
    let mut imported = 0;
    let mut skipped = 0;
    let mut uncategorized = 0;
    let mut min_date: Option<NaiveDate> = None;
    let mut max_date: Option<NaiveDate> = None;

    // Compute sequence numbers for hash stability: group by (date, amount, description)
    let sequences = compute_sequences(transactions);

    for (i, txn) in transactions.iter().enumerate() {
        // Categorize
        let category_path = categorize(
            &txn.description,
            txn.bank_category.as_deref(),
            config_rules,
            &schema.category_mapping,
        );

        let is_uncategorized = category_path == "Uncategorized";
        let category_id = if is_uncategorized {
            None
        } else {
            Some(db::categories::ensure_category(conn, &category_path)?)
        };

        // Compute import hash
        let hash = compute_hash(account_id, txn, sequences[i], txn.reference.as_deref());

        // Insert (dedup via hash)
        let date_str = txn.date.format("%Y-%m-%d").to_string();
        let amount_str = txn.amount.to_string();
        let inserted = db::transactions::insert_transaction(
            conn,
            &db::transactions::InsertTransaction {
                account_id,
                date: &date_str,
                amount: &amount_str,
                description: &txn.description,
                bank_category: txn.bank_category.as_deref(),
                category_id,
                import_hash: &hash,
            },
        )?;

        if inserted {
            imported += 1;
            if is_uncategorized {
                uncategorized += 1;
            }
            min_date = Some(min_date.map_or(txn.date, |d: NaiveDate| d.min(txn.date)));
            max_date = Some(max_date.map_or(txn.date, |d: NaiveDate| d.max(txn.date)));
        } else {
            skipped += 1;
        }
    }

    let date_range = min_date.zip(max_date);
    Ok(ImportResult {
        imported,
        skipped,
        uncategorized,
        date_range,
    })
}

/// Compute sequence numbers for transactions within each (date, amount, description) group.
/// Used for hash stability — identical transactions on the same day get different sequence numbers.
fn compute_sequences(transactions: &[RawTransaction]) -> Vec<u32> {
    let mut counts: HashMap<(NaiveDate, String, String), u32> = HashMap::new();
    transactions
        .iter()
        .map(|txn| {
            let key = (txn.date, txn.amount.to_string(), txn.description.clone());
            let seq = counts.entry(key).or_insert(0);
            *seq += 1;
            *seq
        })
        .collect()
}

/// SHA256(account_id|date|amount|description|sequence_or_reference)
fn compute_hash(
    account_id: i64,
    txn: &RawTransaction,
    sequence: u32,
    reference: Option<&str>,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(account_id.to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(txn.date.format("%Y-%m-%d").to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(txn.amount.to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(txn.description.as_bytes());
    hasher.update(b"|");
    match reference {
        Some(r) => hasher.update(r.as_bytes()),
        None => hasher.update(sequence.to_string().as_bytes()),
    }
    format!("{:x}", hasher.finalize())
}

/// Resolve a format name to a FormatSchema. Config overrides built-in.
pub fn resolve_format(
    name: &str,
    config: &crate::config::Config,
) -> Result<FormatSchema, PennyError> {
    // Config formats take priority
    if let Some(fc) = config.formats.iter().find(|f| f.name == name) {
        let amount_sign = match fc.amount_sign.as_str() {
            "standard" => AmountSign::Standard,
            "flip" => AmountSign::FlipSign,
            "split" => AmountSign::SplitColumns,
            other => {
                return Err(PennyError::Import(format!(
                    "unknown amount_sign '{other}' for format '{}' — use 'standard', 'flip', or 'split'",
                    fc.name
                )))
            }
        };
        return Ok(FormatSchema {
            name: fc.name.clone(),
            columns: ColumnMapping {
                date: fc.date_column.clone(),
                amount: fc.amount_column.clone(),
                description: fc.description_column.clone(),
                category: fc.category_column.clone(),
                reference: fc.reference_column.clone(),
                credit: fc.credit_column.clone(),
                balance: fc.balance_column.clone(),
            },
            date_format: fc.date_format.clone(),
            amount_sign,
            category_mapping: vec![],
        });
    }

    // Then built-ins
    if let Some(schema) = formats::builtin_schemas()
        .into_iter()
        .find(|s| s.name == name)
    {
        return Ok(schema);
    }

    Err(PennyError::Import(format!(
        "unknown format '{name}' — add it to config.toml or use a built-in (amex, sofi, bofa, capital-one)"
    )))
}

fn find_column(headers: &csv::StringRecord, name: &str) -> Result<usize, PennyError> {
    headers
        .iter()
        .position(|h| h == name)
        .ok_or_else(|| PennyError::Import(format!("missing column '{name}' in CSV headers")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn test_schema() -> FormatSchema {
        FormatSchema {
            name: "test".to_string(),
            columns: ColumnMapping {
                date: "Date".to_string(),
                amount: "Amount".to_string(),
                description: "Description".to_string(),
                category: None,
                reference: None,
                credit: None,
                balance: None,
            },
            date_format: "%m/%d/%Y".to_string(),
            amount_sign: AmountSign::Standard,
            category_mapping: vec![],
        }
    }

    #[test]
    fn parse_basic_csv() {
        let csv = "Date,Amount,Description\n01/15/2026,-42.50,Coffee Shop\n01/16/2026,-8.99,Grocery Store\n";
        let result = parse_csv(csv.as_bytes(), &test_schema()).unwrap();
        let txns = &result.transactions;
        assert_eq!(txns.len(), 2);
        assert_eq!(txns[0].date, NaiveDate::from_ymd_opt(2026, 1, 15).unwrap());
        assert_eq!(txns[0].amount, Decimal::new(-4250, 2));
        assert_eq!(txns[0].description, "Coffee Shop");
        assert_eq!(txns[0].bank_category, None);
    }

    #[test]
    fn parse_flipped_sign() {
        let mut schema = test_schema();
        schema.amount_sign = AmountSign::FlipSign;
        let csv = "Date,Amount,Description\n01/15/2026,42.50,Coffee Shop\n";
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap().transactions;
        assert_eq!(txns[0].amount, Decimal::new(-4250, 2));
    }

    #[test]
    fn parse_with_category_column() {
        let mut schema = test_schema();
        schema.columns.category = Some("Category".to_string());
        let csv =
            "Date,Amount,Description,Category\n01/15/2026,-42.50,Coffee Shop,Restaurant-Café\n";
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap().transactions;
        assert_eq!(txns[0].bank_category.as_deref(), Some("Restaurant-Café"));
    }

    #[test]
    fn parse_with_reference_column() {
        let mut schema = test_schema();
        schema.columns.reference = Some("Ref".to_string());
        let csv = "Date,Amount,Description,Ref\n01/15/2026,-42.50,Coffee Shop,ABC123\n";
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap().transactions;
        assert_eq!(txns[0].reference.as_deref(), Some("ABC123"));
    }

    #[test]
    fn parse_empty_category_becomes_none() {
        let mut schema = test_schema();
        schema.columns.category = Some("Category".to_string());
        let csv = "Date,Amount,Description,Category\n01/15/2026,-42.50,Coffee Shop,\n";
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap().transactions;
        assert_eq!(txns[0].bank_category, None);
    }

    #[test]
    fn parse_missing_column_errors() {
        let csv = "Date,Amt,Description\n01/15/2026,-42.50,Coffee Shop\n";
        let err = parse_csv(csv.as_bytes(), &test_schema()).unwrap_err();
        match err {
            PennyError::Import(msg) => assert!(msg.contains("Amount")),
            other => panic!("expected Import error, got: {other:?}"),
        }
    }

    #[test]
    fn parse_bad_date_errors() {
        let csv = "Date,Amount,Description\nnot-a-date,-42.50,Coffee\n";
        let err = parse_csv(csv.as_bytes(), &test_schema()).unwrap_err();
        match err {
            PennyError::Import(msg) => {
                assert!(msg.contains("row 2"));
                assert!(msg.contains("date"));
            }
            other => panic!("expected Import error, got: {other:?}"),
        }
    }

    #[test]
    fn parse_bad_amount_errors() {
        let csv = "Date,Amount,Description\n01/15/2026,xyz,Coffee\n";
        let err = parse_csv(csv.as_bytes(), &test_schema()).unwrap_err();
        match err {
            PennyError::Import(msg) => {
                assert!(msg.contains("row 2"));
                assert!(msg.contains("amount"));
            }
            other => panic!("expected Import error, got: {other:?}"),
        }
    }

    #[test]
    fn parse_empty_csv() {
        let csv = "Date,Amount,Description\n";
        let txns = parse_csv(csv.as_bytes(), &test_schema())
            .unwrap()
            .transactions;
        assert!(txns.is_empty());
    }

    #[test]
    fn parse_different_date_format() {
        let mut schema = test_schema();
        schema.date_format = "%Y-%m-%d".to_string();
        let csv = "Date,Amount,Description\n2026-01-15,-42.50,Coffee\n";
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap().transactions;
        assert_eq!(txns[0].date, NaiveDate::from_ymd_opt(2026, 1, 15).unwrap());
    }

    #[test]
    fn parse_extra_columns_ignored() {
        let csv = "Date,Amount,Description,Extra1,Extra2\n01/15/2026,-42.50,Coffee,foo,bar\n";
        let txns = parse_csv(csv.as_bytes(), &test_schema())
            .unwrap()
            .transactions;
        assert_eq!(txns.len(), 1);
        assert_eq!(txns[0].description, "Coffee");
    }

    #[test]
    fn resolve_builtin_amex() {
        let config = Config::default();
        let schema = resolve_format("amex", &config).unwrap();
        assert_eq!(schema.name, "amex");
        assert_eq!(schema.amount_sign, AmountSign::FlipSign);
    }

    #[test]
    fn resolve_unknown_format_errors() {
        let config = Config::default();
        let err = resolve_format("nonexistent", &config).unwrap_err();
        match err {
            PennyError::Import(msg) => assert!(msg.contains("nonexistent")),
            other => panic!("expected Import error, got: {other:?}"),
        }
    }

    #[test]
    fn resolve_config_overrides_builtin() {
        let config = Config::parse(
            r#"
[[formats]]
name = "amex"
date_column = "Trans Date"
amount_column = "Amt"
description_column = "Memo"
date_format = "%Y-%m-%d"
amount_sign = "standard"
"#,
        )
        .unwrap();
        let schema = resolve_format("amex", &config).unwrap();
        assert_eq!(schema.columns.date, "Trans Date");
        assert_eq!(schema.amount_sign, AmountSign::Standard);
    }

    #[test]
    fn resolve_config_custom_format() {
        let config = Config::parse(
            r#"
[[formats]]
name = "my-bank"
date_column = "Date"
amount_column = "Amount"
description_column = "Desc"
date_format = "%m/%d/%Y"
amount_sign = "flip"
category_column = "Cat"
reference_column = "RefID"
"#,
        )
        .unwrap();
        let schema = resolve_format("my-bank", &config).unwrap();
        assert_eq!(schema.name, "my-bank");
        assert_eq!(schema.amount_sign, AmountSign::FlipSign);
        assert_eq!(schema.columns.category.as_deref(), Some("Cat"));
        assert_eq!(schema.columns.reference.as_deref(), Some("RefID"));
        assert!(schema.category_mapping.is_empty());
    }

    #[test]
    fn resolve_bad_amount_sign_errors() {
        let config = Config::parse(
            r#"
[[formats]]
name = "bad"
date_column = "Date"
amount_column = "Amount"
description_column = "Desc"
date_format = "%m/%d/%Y"
amount_sign = "wrong"
"#,
        )
        .unwrap();
        let err = resolve_format("bad", &config).unwrap_err();
        match err {
            PennyError::Import(msg) => assert!(msg.contains("wrong")),
            other => panic!("expected Import error, got: {other:?}"),
        }
    }

    // --- Hashing tests ---

    #[test]
    fn hash_deterministic() {
        let txn = RawTransaction {
            date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            amount: Decimal::new(-4250, 2),
            description: "Coffee".to_string(),
            bank_category: None,
            reference: None,
        };
        let h1 = compute_hash(1, &txn, 1, None);
        let h2 = compute_hash(1, &txn, 1, None);
        assert_eq!(h1, h2);
    }

    #[test]
    fn hash_differs_by_sequence() {
        let txn = RawTransaction {
            date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            amount: Decimal::new(-4250, 2),
            description: "Coffee".to_string(),
            bank_category: None,
            reference: None,
        };
        let h1 = compute_hash(1, &txn, 1, None);
        let h2 = compute_hash(1, &txn, 2, None);
        assert_ne!(h1, h2);
    }

    #[test]
    fn hash_uses_reference_over_sequence() {
        let txn = RawTransaction {
            date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            amount: Decimal::new(-4250, 2),
            description: "Coffee".to_string(),
            bank_category: None,
            reference: Some("REF123".to_string()),
        };
        // Same reference with different sequences → same hash
        let h1 = compute_hash(1, &txn, 1, Some("REF123"));
        let h2 = compute_hash(1, &txn, 2, Some("REF123"));
        assert_eq!(h1, h2);
    }

    #[test]
    fn sequence_assignment() {
        let txns = vec![
            RawTransaction {
                date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                amount: Decimal::new(-450, 2),
                description: "Coffee".to_string(),
                bank_category: None,
                reference: None,
            },
            RawTransaction {
                date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                amount: Decimal::new(-450, 2),
                description: "Coffee".to_string(),
                bank_category: None,
                reference: None,
            },
            RawTransaction {
                date: NaiveDate::from_ymd_opt(2026, 1, 16).unwrap(),
                amount: Decimal::new(-450, 2),
                description: "Coffee".to_string(),
                bank_category: None,
                reference: None,
            },
        ];
        let seqs = compute_sequences(&txns);
        assert_eq!(seqs, vec![1, 2, 1]); // Two identical on 1/15, one on 1/16
    }

    // --- Import integration tests ---

    #[test]
    fn import_basic() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct_id = db::accounts::ensure_account(&conn, "Test", Some("credit")).unwrap();

        let txns = vec![
            RawTransaction {
                date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                amount: Decimal::new(-4250, 2),
                description: "COFFEE SHOP".to_string(),
                bank_category: Some("Restaurant-Café".to_string()),
                reference: None,
            },
            RawTransaction {
                date: NaiveDate::from_ymd_opt(2026, 1, 16).unwrap(),
                amount: Decimal::new(-8733, 2),
                description: "GROCERY STORE".to_string(),
                bank_category: Some("Merchandise & Supplies-Groceries".to_string()),
                reference: None,
            },
        ];

        let schema = formats::amex();
        let result = import_transactions(&conn, &txns, acct_id, &[], &schema).unwrap();
        assert_eq!(result.imported, 2);
        assert_eq!(result.skipped, 0);
        assert_eq!(result.uncategorized, 0);
        assert_eq!(
            result.date_range,
            Some((
                NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                NaiveDate::from_ymd_opt(2026, 1, 16).unwrap()
            ))
        );
    }

    #[test]
    fn import_dedup_on_reimport() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct_id = db::accounts::ensure_account(&conn, "Test", Some("credit")).unwrap();

        let txns = vec![RawTransaction {
            date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            amount: Decimal::new(-4250, 2),
            description: "COFFEE".to_string(),
            bank_category: None,
            reference: None,
        }];

        let schema = test_schema();
        import_transactions(&conn, &txns, acct_id, &[], &schema).unwrap();
        let result = import_transactions(&conn, &txns, acct_id, &[], &schema).unwrap();
        assert_eq!(result.imported, 0);
        assert_eq!(result.skipped, 1);
    }

    #[test]
    fn import_uncategorized_counted() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct_id = db::accounts::ensure_account(&conn, "Test", Some("credit")).unwrap();

        let txns = vec![RawTransaction {
            date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            amount: Decimal::new(-4250, 2),
            description: "RANDOM".to_string(),
            bank_category: None,
            reference: None,
        }];

        let schema = test_schema(); // no category mappings
        let result = import_transactions(&conn, &txns, acct_id, &[], &schema).unwrap();
        assert_eq!(result.imported, 1);
        assert_eq!(result.uncategorized, 1);
    }

    #[test]
    fn import_dedup_does_not_inflate_uncategorized() {
        // Regression: uncategorized count should only reflect actually-imported rows
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct_id = db::accounts::ensure_account(&conn, "Test", Some("credit")).unwrap();

        let txns = vec![RawTransaction {
            date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            amount: Decimal::new(-4250, 2),
            description: "RANDOM".to_string(),
            bank_category: None,
            reference: None,
        }];

        let schema = test_schema();
        import_transactions(&conn, &txns, acct_id, &[], &schema).unwrap();
        // Re-import same data
        let result = import_transactions(&conn, &txns, acct_id, &[], &schema).unwrap();
        assert_eq!(result.imported, 0);
        assert_eq!(result.skipped, 1);
        assert_eq!(
            result.uncategorized, 0,
            "skipped dupes should not count as uncategorized"
        );
    }

    // --- SplitColumns tests ---

    #[test]
    fn parse_split_columns_debit() {
        let schema = FormatSchema {
            name: "split-test".to_string(),
            columns: ColumnMapping {
                date: "Date".to_string(),
                amount: "Debit".to_string(),
                description: "Description".to_string(),
                category: None,
                reference: None,
                credit: Some("Credit".to_string()),
                balance: None,
            },
            date_format: "%Y-%m-%d".to_string(),
            amount_sign: AmountSign::SplitColumns,
            category_mapping: vec![],
        };
        let csv = "Date,Description,Debit,Credit\n2026-01-15,Coffee,4.50,\n";
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap().transactions;
        assert_eq!(txns.len(), 1);
        assert_eq!(txns[0].amount, Decimal::new(-450, 2)); // debit negated
    }

    #[test]
    fn parse_split_columns_credit() {
        let schema = FormatSchema {
            name: "split-test".to_string(),
            columns: ColumnMapping {
                date: "Date".to_string(),
                amount: "Debit".to_string(),
                description: "Description".to_string(),
                category: None,
                reference: None,
                credit: Some("Credit".to_string()),
                balance: None,
            },
            date_format: "%Y-%m-%d".to_string(),
            amount_sign: AmountSign::SplitColumns,
            category_mapping: vec![],
        };
        let csv = "Date,Description,Debit,Credit\n2026-01-15,Refund,,25.00\n";
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap().transactions;
        assert_eq!(txns.len(), 1);
        assert_eq!(txns[0].amount, Decimal::new(2500, 2)); // credit positive
    }

    #[test]
    fn parse_split_columns_both_empty_errors() {
        let schema = FormatSchema {
            name: "split-test".to_string(),
            columns: ColumnMapping {
                date: "Date".to_string(),
                amount: "Debit".to_string(),
                description: "Description".to_string(),
                category: None,
                reference: None,
                credit: Some("Credit".to_string()),
                balance: None,
            },
            date_format: "%Y-%m-%d".to_string(),
            amount_sign: AmountSign::SplitColumns,
            category_mapping: vec![],
        };
        let csv = "Date,Description,Debit,Credit\n2026-01-15,Mystery,,\n";
        let err = parse_csv(csv.as_bytes(), &schema).unwrap_err();
        match err {
            PennyError::Import(msg) => assert!(msg.contains("both debit and credit")),
            other => panic!("expected Import error, got: {other:?}"),
        }
    }

    // --- Preamble skipping tests ---

    #[test]
    fn parse_with_preamble() {
        let schema = FormatSchema {
            name: "preamble-test".to_string(),
            columns: ColumnMapping {
                date: "Date".to_string(),
                amount: "Amount".to_string(),
                description: "Description".to_string(),
                category: None,
                reference: None,
                credit: None,
                balance: None,
            },
            date_format: "%m/%d/%Y".to_string(),
            amount_sign: AmountSign::Standard,
            category_mapping: vec![],
        };
        let csv = "Summary Report\nAccount: 1234\nTotal: $500\n\nDate,Description,Amount\n01/15/2026,Coffee,-4.50\n01/16/2026,Grocery,-8.99\n";
        let result = parse_csv(csv.as_bytes(), &schema).unwrap();
        assert_eq!(result.transactions.len(), 2);
        assert_eq!(result.transactions[0].description, "Coffee");
        assert_eq!(result.transactions[0].amount, Decimal::new(-450, 2));
    }

    #[test]
    fn parse_preamble_no_header_found_errors() {
        let schema = FormatSchema {
            name: "preamble-test".to_string(),
            columns: ColumnMapping {
                date: "Date".to_string(),
                amount: "Amount".to_string(),
                description: "Description".to_string(),
                category: None,
                reference: None,
                credit: None,
                balance: None,
            },
            date_format: "%m/%d/%Y".to_string(),
            amount_sign: AmountSign::Standard,
            category_mapping: vec![],
        };
        let csv = "No,Headers,Here\nJust,Junk,Data\n";
        let err = parse_csv(csv.as_bytes(), &schema).unwrap_err();
        match err {
            PennyError::Import(msg) => assert!(msg.contains("couldn't find header row")),
            other => panic!("expected Import error, got: {other:?}"),
        }
    }

    // --- Balance extraction tests ---

    #[test]
    fn parse_extracts_ending_balance() {
        let schema = FormatSchema {
            name: "balance-test".to_string(),
            columns: ColumnMapping {
                date: "Date".to_string(),
                amount: "Amount".to_string(),
                description: "Description".to_string(),
                category: None,
                reference: None,
                credit: None,
                balance: Some("Balance".to_string()),
            },
            date_format: "%Y-%m-%d".to_string(),
            amount_sign: AmountSign::Standard,
            category_mapping: vec![],
        };
        let csv = "Date,Amount,Description,Balance\n2026-01-15,-50.00,Coffee,1000.00\n2026-01-16,-25.00,Lunch,975.00\n";
        let result = parse_csv(csv.as_bytes(), &schema).unwrap();
        assert_eq!(result.transactions.len(), 2);
        assert_eq!(result.ending_balance, Some(Decimal::new(97500, 2)));
    }

    #[test]
    fn parse_no_balance_column_returns_none() {
        let csv = "Date,Amount,Description\n01/15/2026,-50.00,Coffee\n";
        let result = parse_csv(csv.as_bytes(), &test_schema()).unwrap();
        assert_eq!(result.ending_balance, None);
    }

    // --- Config split format ---

    #[test]
    fn resolve_config_split_format() {
        let config = Config::parse(
            r#"
[[formats]]
name = "my-card"
date_column = "Date"
amount_column = "Debit"
credit_column = "Credit"
balance_column = "Balance"
description_column = "Desc"
date_format = "%Y-%m-%d"
amount_sign = "split"
"#,
        )
        .unwrap();
        let schema = resolve_format("my-card", &config).unwrap();
        assert_eq!(schema.amount_sign, AmountSign::SplitColumns);
        assert_eq!(schema.columns.credit.as_deref(), Some("Credit"));
        assert_eq!(schema.columns.balance.as_deref(), Some("Balance"));
    }
}
