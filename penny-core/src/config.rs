use std::path::Path;

use serde::Deserialize;

use crate::error::PennyError;

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub default_account: Option<String>,
    pub default_format: Option<String>,
    pub categorize: CategorizeConfig,
    pub formats: Vec<FormatConfig>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct CategorizeConfig {
    pub rules: Vec<CategorizeRule>,
}

#[derive(Debug, Deserialize)]
pub struct CategorizeRule {
    pub pattern: String,
    pub category: String,
}

#[derive(Debug, Deserialize)]
pub struct FormatConfig {
    pub name: String,
    pub date_column: String,
    pub amount_column: String,
    pub description_column: String,
    pub date_format: String,
    pub amount_sign: String,
    pub category_column: Option<String>,
    pub reference_column: Option<String>,
    pub credit_column: Option<String>,
    pub balance_column: Option<String>,
}

impl Config {
    pub fn parse(s: &str) -> Result<Self, PennyError> {
        toml::from_str(s).map_err(|e| PennyError::Config(format!("failed to parse config: {e}")))
    }

    pub fn load(path: &Path) -> Result<Self, PennyError> {
        match std::fs::read_to_string(path) {
            Ok(contents) => Self::parse(&contents),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(PennyError::Config(format!(
                "can't read '{}': {e}",
                path.display()
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_empty_config() {
        let config = Config::parse("").unwrap();
        assert_eq!(config.default_account, None);
        assert_eq!(config.default_format, None);
        assert!(config.categorize.rules.is_empty());
        assert!(config.formats.is_empty());
    }

    #[test]
    fn load_full_config() {
        let toml = r#"
default_account = "Amex Gold"
default_format = "amex"

[[categorize.rules]]
pattern = "claude.ai"
category = "Software > AI"

[[categorize.rules]]
pattern = "grubhub"
category = "Food > Delivery"

[[formats]]
name = "my-bank"
date_column = "Trans Date"
amount_column = "Amount"
description_column = "Memo"
date_format = "%Y-%m-%d"
amount_sign = "standard"
"#;
        let config = Config::parse(toml).unwrap();
        assert_eq!(config.default_account.as_deref(), Some("Amex Gold"));
        assert_eq!(config.default_format.as_deref(), Some("amex"));
        assert_eq!(config.categorize.rules.len(), 2);
        assert_eq!(config.categorize.rules[0].pattern, "claude.ai");
        assert_eq!(config.categorize.rules[0].category, "Software > AI");
        assert_eq!(config.formats.len(), 1);
        assert_eq!(config.formats[0].name, "my-bank");
        assert_eq!(config.formats[0].amount_sign, "standard");
    }

    #[test]
    fn load_partial_config() {
        let config = Config::parse("default_format = \"amex\"").unwrap();
        assert_eq!(config.default_format.as_deref(), Some("amex"));
        assert_eq!(config.default_account, None);
        assert!(config.categorize.rules.is_empty());
        assert!(config.formats.is_empty());
    }

    #[test]
    fn load_config_malformed_toml() {
        let result = Config::parse("not valid [[ toml");
        assert!(result.is_err());
        match result.unwrap_err() {
            PennyError::Config(msg) => assert!(msg.contains("parse")),
            other => panic!("expected Config error, got: {other:?}"),
        }
    }

    #[test]
    fn load_config_missing_file() {
        let config = Config::load(Path::new("/nonexistent/config.toml")).unwrap();
        assert_eq!(config.default_account, None);
    }

    #[test]
    fn format_config_optional_fields() {
        let toml = r#"
[[formats]]
name = "simple"
date_column = "Date"
amount_column = "Amt"
description_column = "Desc"
date_format = "%m/%d/%Y"
amount_sign = "flip"
"#;
        let config = Config::parse(toml).unwrap();
        let fmt = &config.formats[0];
        assert_eq!(fmt.category_column, None);
        assert_eq!(fmt.reference_column, None);
    }
}
