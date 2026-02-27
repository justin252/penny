use super::{AmountSign, CategoryMap, ColumnMapping, FormatSchema};

pub fn amex() -> FormatSchema {
    FormatSchema {
        name: "amex".to_string(),
        columns: ColumnMapping {
            date: "Date".to_string(),
            amount: "Amount".to_string(),
            description: "Description".to_string(),
            category: Some("Category".to_string()),
            reference: Some("Reference".to_string()),
            credit: None,
            balance: None,
        },
        date_format: "%m/%d/%Y".to_string(),
        amount_sign: AmountSign::FlipSign,
        category_mapping: vec![
            CategoryMap {
                pattern: "Restaurant-*".to_string(),
                category: "Food > Restaurants".to_string(),
                subcategory_delimiter: Some("-".to_string()),
            },
            CategoryMap {
                pattern: "Merchandise & Supplies-Groceries".to_string(),
                category: "Food > Groceries".to_string(),
                subcategory_delimiter: None,
            },
            CategoryMap {
                pattern: "Merchandise & Supplies-*".to_string(),
                category: "Shopping".to_string(),
                subcategory_delimiter: None,
            },
            CategoryMap {
                pattern: "Entertainment-*".to_string(),
                category: "Entertainment".to_string(),
                subcategory_delimiter: None,
            },
            CategoryMap {
                pattern: "Transportation-*".to_string(),
                category: "Transport".to_string(),
                subcategory_delimiter: None,
            },
            CategoryMap {
                pattern: "Business Services-*".to_string(),
                category: "Business".to_string(),
                subcategory_delimiter: None,
            },
            CategoryMap {
                pattern: "Fees & Adjustments-*".to_string(),
                category: "Fees".to_string(),
                subcategory_delimiter: None,
            },
            CategoryMap {
                pattern: "Communication-*".to_string(),
                category: "Utilities > Communication".to_string(),
                subcategory_delimiter: None,
            },
        ],
    }
}

pub fn sofi() -> FormatSchema {
    FormatSchema {
        name: "sofi".to_string(),
        columns: ColumnMapping {
            date: "Date".to_string(),
            amount: "Amount".to_string(),
            description: "Description".to_string(),
            category: Some("Type".to_string()),
            reference: None,
            credit: None,
            balance: Some("Current balance".to_string()),
        },
        date_format: "%Y-%m-%d".to_string(),
        amount_sign: AmountSign::Standard,
        category_mapping: vec![],
    }
}

pub fn bofa() -> FormatSchema {
    FormatSchema {
        name: "bofa".to_string(),
        columns: ColumnMapping {
            date: "Date".to_string(),
            amount: "Amount".to_string(),
            description: "Description".to_string(),
            category: None,
            reference: None,
            credit: None,
            balance: Some("Running Bal.".to_string()),
        },
        date_format: "%m/%d/%Y".to_string(),
        amount_sign: AmountSign::Standard,
        category_mapping: vec![],
    }
}

pub fn capital_one() -> FormatSchema {
    FormatSchema {
        name: "capital-one".to_string(),
        columns: ColumnMapping {
            date: "Transaction Date".to_string(),
            amount: "Debit".to_string(),
            description: "Description".to_string(),
            category: Some("Category".to_string()),
            reference: None,
            credit: Some("Credit".to_string()),
            balance: None,
        },
        date_format: "%Y-%m-%d".to_string(),
        amount_sign: AmountSign::SplitColumns,
        category_mapping: vec![],
    }
}

pub fn all_formats() -> Vec<FormatSchema> {
    vec![amex(), sofi(), bofa(), capital_one()]
}

pub fn builtin_schemas() -> Vec<FormatSchema> {
    all_formats()
}

/// Detect format from CSV headers by matching unique fingerprints.
/// Returns None if zero or multiple formats match.
pub fn detect_format(headers: &[&str]) -> Option<FormatSchema> {
    let has = |name: &str| headers.contains(&name);

    let mut matches = Vec::new();

    if has("Reference") && has("Extended Details") {
        matches.push(amex());
    }
    if has("Current balance") && has("Status") {
        matches.push(sofi());
    }
    if has("Running Bal.") {
        matches.push(bofa());
    }
    if has("Transaction Date") && has("Posted Date") && has("Card No.") {
        matches.push(capital_one());
    }

    if matches.len() == 1 {
        matches.pop()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;

    #[test]
    fn amex_schema_basics() {
        let schema = amex();
        assert_eq!(schema.name, "amex");
        assert_eq!(schema.amount_sign, AmountSign::FlipSign);
        assert_eq!(schema.date_format, "%m/%d/%Y");
        assert_eq!(schema.columns.category.as_deref(), Some("Category"));
        assert_eq!(schema.columns.reference.as_deref(), Some("Reference"));
    }

    #[test]
    fn amex_category_mappings_present() {
        let schema = amex();
        assert!(!schema.category_mapping.is_empty());
        let restaurant = schema
            .category_mapping
            .iter()
            .find(|m| m.pattern == "Restaurant-*")
            .expect("should have restaurant mapping");
        assert_eq!(restaurant.category, "Food > Restaurants");
        assert_eq!(restaurant.subcategory_delimiter.as_deref(), Some("-"));
    }

    #[test]
    fn amex_parses_real_csv() {
        use crate::import::parse_csv;

        let csv = "\
Date,Description,Amount,Extended Details,Appears On Your Statement As,Address,City/State,Zip Code,Country,Reference,Category\n\
01/15/2026,COFFEE SHOP,4.50,,,,,,,320260150001,Restaurant-Café\n\
01/16/2026,GROCERY STORE,87.33,,,,,,,320260160001,Merchandise & Supplies-Groceries\n";

        let schema = amex();
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap().transactions;
        assert_eq!(txns.len(), 2);

        // FlipSign: positive → negative
        assert_eq!(txns[0].amount, Decimal::new(-450, 2));
        assert_eq!(txns[0].description, "COFFEE SHOP");
        assert_eq!(txns[0].bank_category.as_deref(), Some("Restaurant-Café"));
        assert_eq!(txns[0].reference.as_deref(), Some("320260150001"));

        assert_eq!(txns[1].amount, Decimal::new(-8733, 2));
        assert_eq!(
            txns[1].bank_category.as_deref(),
            Some("Merchandise & Supplies-Groceries")
        );
    }

    // --- SoFi ---

    #[test]
    fn sofi_schema_basics() {
        let schema = sofi();
        assert_eq!(schema.name, "sofi");
        assert_eq!(schema.amount_sign, AmountSign::Standard);
        assert_eq!(schema.date_format, "%Y-%m-%d");
        assert_eq!(schema.columns.category.as_deref(), Some("Type"));
        assert_eq!(schema.columns.balance.as_deref(), Some("Current balance"));
    }

    #[test]
    fn sofi_parses_sample_csv() {
        use crate::import::parse_csv;

        let csv = include_str!("../../tests/fixtures/sofi_sample.csv");
        let result = parse_csv(csv.as_bytes(), &sofi()).unwrap();
        assert_eq!(result.transactions.len(), 4);

        // First row: deposit
        assert_eq!(result.transactions[0].amount, Decimal::new(350000, 2));
        assert_eq!(
            result.transactions[0].bank_category.as_deref(),
            Some("DIRECT_DEPOSIT")
        );

        // Second row: withdrawal
        assert_eq!(result.transactions[1].amount, Decimal::new(-50000, 2));

        // Third row: interest
        assert_eq!(result.transactions[2].amount, Decimal::new(1235, 2));

        // Ending balance from last row
        assert_eq!(result.ending_balance, Some(Decimal::new(2781235, 2)));
    }

    // --- BofA ---

    #[test]
    fn bofa_schema_basics() {
        let schema = bofa();
        assert_eq!(schema.name, "bofa");
        assert_eq!(schema.amount_sign, AmountSign::Standard);
        assert_eq!(schema.date_format, "%m/%d/%Y");
        assert_eq!(schema.columns.balance.as_deref(), Some("Running Bal."));
        assert_eq!(schema.columns.category, None);
    }

    #[test]
    fn bofa_parses_sample_csv() {
        use crate::import::parse_csv;

        let csv = include_str!("../../tests/fixtures/bofa_sample.csv");
        let result = parse_csv(csv.as_bytes(), &bofa()).unwrap();
        assert_eq!(result.transactions.len(), 4);

        // First data row: deposit
        assert_eq!(result.transactions[0].amount, Decimal::new(350000, 2));
        assert_eq!(result.transactions[0].description, "DIRECT DEP ACME CORP");

        // Second data row: costco
        assert_eq!(result.transactions[1].amount, Decimal::new(-8733, 2));

        // Ending balance from last data row
        assert_eq!(result.ending_balance, Some(Decimal::new(825017, 2)));
    }

    // --- Capital One ---

    #[test]
    fn capital_one_schema_basics() {
        let schema = capital_one();
        assert_eq!(schema.name, "capital-one");
        assert_eq!(schema.amount_sign, AmountSign::SplitColumns);
        assert_eq!(schema.date_format, "%Y-%m-%d");
        assert_eq!(schema.columns.credit.as_deref(), Some("Credit"));
        assert_eq!(schema.columns.category.as_deref(), Some("Category"));
    }

    #[test]
    fn capital_one_parses_sample_csv() {
        use crate::import::parse_csv;

        let csv = include_str!("../../tests/fixtures/capital_one_sample.csv");
        let result = parse_csv(csv.as_bytes(), &capital_one()).unwrap();
        assert_eq!(result.transactions.len(), 4);

        // Debit rows: negated
        assert_eq!(result.transactions[0].amount, Decimal::new(-4250, 2));
        assert_eq!(result.transactions[0].description, "TRADER JOES #123");
        assert_eq!(
            result.transactions[0].bank_category.as_deref(),
            Some("Merchandise")
        );

        // Credit row: positive
        assert_eq!(result.transactions[3].amount, Decimal::new(50000, 2));

        // No balance column
        assert_eq!(result.ending_balance, None);
    }

    // --- Auto-detection ---

    #[test]
    fn detect_amex_headers() {
        let headers = vec![
            "Date",
            "Description",
            "Amount",
            "Extended Details",
            "Appears On Your Statement As",
            "Address",
            "City/State",
            "Zip Code",
            "Country",
            "Reference",
            "Category",
        ];
        let fmt = detect_format(&headers).unwrap();
        assert_eq!(fmt.name, "amex");
    }

    #[test]
    fn detect_sofi_headers() {
        let headers = vec![
            "Date",
            "Description",
            "Type",
            "Amount",
            "Current balance",
            "Status",
        ];
        let fmt = detect_format(&headers).unwrap();
        assert_eq!(fmt.name, "sofi");
    }

    #[test]
    fn detect_bofa_headers() {
        let headers = vec!["Date", "Description", "Amount", "Running Bal."];
        let fmt = detect_format(&headers).unwrap();
        assert_eq!(fmt.name, "bofa");
    }

    #[test]
    fn detect_capital_one_headers() {
        let headers = vec![
            "Transaction Date",
            "Posted Date",
            "Card No.",
            "Description",
            "Category",
            "Debit",
            "Credit",
        ];
        let fmt = detect_format(&headers).unwrap();
        assert_eq!(fmt.name, "capital-one");
    }

    #[test]
    fn detect_unknown_headers_returns_none() {
        let headers = vec!["Col1", "Col2", "Col3"];
        assert!(detect_format(&headers).is_none());
    }

    #[test]
    fn all_formats_returns_four() {
        assert_eq!(all_formats().len(), 4);
    }
}
