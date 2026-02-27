pub mod formats;

use std::io::Read;

use chrono::NaiveDate;
use rust_decimal::Decimal;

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
}

#[derive(Debug, Clone, PartialEq)]
pub enum AmountSign {
    Standard,
    FlipSign,
}

#[derive(Debug, Clone)]
pub struct CategoryMap {
    pub pattern: String,
    pub category: String,
    pub subcategory_delimiter: Option<String>,
}

pub fn parse_csv(
    reader: impl Read,
    schema: &FormatSchema,
) -> Result<Vec<RawTransaction>, PennyError> {
    let mut csv_reader = csv::Reader::from_reader(reader);
    let headers = csv_reader
        .headers()
        .map_err(|e| PennyError::Import(format!("failed to read CSV headers: {e}")))?
        .clone();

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

    let mut transactions = Vec::new();

    for (row_num, result) in csv_reader.records().enumerate() {
        let record = result
            .map_err(|e| PennyError::Import(format!("failed to read row {}: {e}", row_num + 2)))?;

        let date_str = record.get(date_idx).ok_or_else(|| {
            PennyError::Import(format!("row {}: missing date column", row_num + 2))
        })?;
        let date = NaiveDate::parse_from_str(date_str, &schema.date_format).map_err(|e| {
            PennyError::Import(format!(
                "row {}: can't parse date '{}': {e}",
                row_num + 2,
                date_str
            ))
        })?;

        let amount_str = record.get(amount_idx).ok_or_else(|| {
            PennyError::Import(format!("row {}: missing amount column", row_num + 2))
        })?;
        let mut amount: Decimal = amount_str.parse().map_err(|e| {
            PennyError::Import(format!(
                "row {}: can't parse amount '{}': {e}",
                row_num + 2,
                amount_str
            ))
        })?;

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

        transactions.push(RawTransaction {
            date,
            amount,
            description,
            bank_category,
            reference,
        });
    }

    Ok(transactions)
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
            other => {
                return Err(PennyError::Import(format!(
                    "unknown amount_sign '{other}' for format '{}' — use 'standard' or 'flip'",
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
        "unknown format '{name}' — add it to config.toml or use a built-in (amex)"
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
            },
            date_format: "%m/%d/%Y".to_string(),
            amount_sign: AmountSign::Standard,
            category_mapping: vec![],
        }
    }

    #[test]
    fn parse_basic_csv() {
        let csv = "Date,Amount,Description\n01/15/2026,-42.50,Coffee Shop\n01/16/2026,-8.99,Grocery Store\n";
        let txns = parse_csv(csv.as_bytes(), &test_schema()).unwrap();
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
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap();
        assert_eq!(txns[0].amount, Decimal::new(-4250, 2));
    }

    #[test]
    fn parse_with_category_column() {
        let mut schema = test_schema();
        schema.columns.category = Some("Category".to_string());
        let csv =
            "Date,Amount,Description,Category\n01/15/2026,-42.50,Coffee Shop,Restaurant-Café\n";
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap();
        assert_eq!(txns[0].bank_category.as_deref(), Some("Restaurant-Café"));
    }

    #[test]
    fn parse_with_reference_column() {
        let mut schema = test_schema();
        schema.columns.reference = Some("Ref".to_string());
        let csv = "Date,Amount,Description,Ref\n01/15/2026,-42.50,Coffee Shop,ABC123\n";
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap();
        assert_eq!(txns[0].reference.as_deref(), Some("ABC123"));
    }

    #[test]
    fn parse_empty_category_becomes_none() {
        let mut schema = test_schema();
        schema.columns.category = Some("Category".to_string());
        let csv = "Date,Amount,Description,Category\n01/15/2026,-42.50,Coffee Shop,\n";
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap();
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
        let txns = parse_csv(csv.as_bytes(), &test_schema()).unwrap();
        assert!(txns.is_empty());
    }

    #[test]
    fn parse_different_date_format() {
        let mut schema = test_schema();
        schema.date_format = "%Y-%m-%d".to_string();
        let csv = "Date,Amount,Description\n2026-01-15,-42.50,Coffee\n";
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap();
        assert_eq!(txns[0].date, NaiveDate::from_ymd_opt(2026, 1, 15).unwrap());
    }

    #[test]
    fn parse_extra_columns_ignored() {
        let csv = "Date,Amount,Description,Extra1,Extra2\n01/15/2026,-42.50,Coffee,foo,bar\n";
        let txns = parse_csv(csv.as_bytes(), &test_schema()).unwrap();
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
}
