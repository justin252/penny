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

pub fn builtin_schemas() -> Vec<FormatSchema> {
    vec![amex()]
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let txns = parse_csv(csv.as_bytes(), &schema).unwrap();
        assert_eq!(txns.len(), 2);

        // FlipSign: positive → negative
        assert_eq!(txns[0].amount, rust_decimal::Decimal::new(-450, 2));
        assert_eq!(txns[0].description, "COFFEE SHOP");
        assert_eq!(txns[0].bank_category.as_deref(), Some("Restaurant-Café"));
        assert_eq!(txns[0].reference.as_deref(), Some("320260150001"));

        assert_eq!(txns[1].amount, rust_decimal::Decimal::new(-8733, 2));
        assert_eq!(
            txns[1].bank_category.as_deref(),
            Some("Merchandise & Supplies-Groceries")
        );
    }
}
