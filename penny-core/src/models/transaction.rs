use chrono::NaiveDate;
use rust_decimal::Decimal;

/// Raw transaction from CSV parsing, before DB insertion.
pub struct RawTransaction {
    pub date: NaiveDate,
    pub amount: Decimal,
    pub description: String,
    pub bank_category: Option<String>,
}

/// Transaction stored in the database.
pub struct Transaction {
    pub id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub amount: Decimal,
    pub description: String,
    pub bank_category: Option<String>,
    pub category_id: Option<i64>,
    pub notes: Option<String>,
    pub import_hash: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn raw_transaction_expense() {
        let tx = RawTransaction {
            date: NaiveDate::from_ymd_opt(2026, 2, 15).unwrap(),
            amount: dec!(-42.50),
            description: "SWEETGREEN".to_string(),
            bank_category: Some("Restaurant-Fast Food".to_string()),
        };

        assert_eq!(tx.date, NaiveDate::from_ymd_opt(2026, 2, 15).unwrap());
        assert!(tx.amount < Decimal::ZERO);
        assert_eq!(tx.bank_category, Some("Restaurant-Fast Food".to_string()));
    }

    #[test]
    fn raw_transaction_no_category() {
        let tx = RawTransaction {
            date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            amount: dec!(100.00),
            description: "VENMO PAYMENT".to_string(),
            bank_category: None,
        };

        assert!(tx.amount > Decimal::ZERO);
        assert_eq!(tx.bank_category, None);
    }

    #[test]
    fn transaction_with_all_fields() {
        let tx = Transaction {
            id: 1,
            account_id: 1,
            date: NaiveDate::from_ymd_opt(2026, 2, 15).unwrap(),
            amount: dec!(-42.50),
            description: "SWEETGREEN".to_string(),
            bank_category: Some("Restaurant-Fast Food".to_string()),
            category_id: Some(5),
            notes: None,
            import_hash: "abc123".to_string(),
        };

        assert_eq!(tx.account_id, 1);
        assert_eq!(tx.category_id, Some(5));
        assert_eq!(tx.notes, None);
    }
}
