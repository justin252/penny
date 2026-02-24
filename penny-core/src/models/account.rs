pub struct Account {
    pub id: i64,
    pub name: String,
    pub account_type: String,
    pub institution: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_account() {
        let acct = Account {
            id: 1,
            name: "Amex Gold".to_string(),
            account_type: "credit".to_string(),
            institution: Some("Amex".to_string()),
        };

        assert_eq!(acct.name, "Amex Gold");
        assert_eq!(acct.account_type, "credit");
        assert_eq!(acct.institution, Some("Amex".to_string()));
    }

    #[test]
    fn account_without_institution() {
        let acct = Account {
            id: 1,
            name: "Cash".to_string(),
            account_type: "checking".to_string(),
            institution: None,
        };

        assert_eq!(acct.institution, None);
    }
}
