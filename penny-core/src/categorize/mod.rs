use crate::config::CategorizeRule;
use crate::import::CategoryMap;

/// Result of categorization: the penny category path (e.g. "Food > Restaurants > Bar & Café").
pub fn categorize(
    description: &str,
    bank_category: Option<&str>,
    config_rules: &[CategorizeRule],
    schema_mappings: &[CategoryMap],
) -> String {
    // 1. Config rules — substring match, case-insensitive, first-match-wins
    let desc_lower = description.to_lowercase();
    for rule in config_rules {
        if desc_lower.contains(&rule.pattern.to_lowercase()) {
            return rule.category.clone();
        }
    }

    // 2. Bank category mapping — prefix-wildcard match
    if let Some(bank_cat) = bank_category {
        for mapping in schema_mappings {
            if let Some(matched) = match_bank_category(bank_cat, mapping) {
                return matched;
            }
        }
    }

    // 3. No match
    "Uncategorized".to_string()
}

/// Match a bank category string against a CategoryMap pattern.
/// Patterns ending with `*` match any string with that prefix.
/// When subcategory_delimiter is set, appends the portion after the delimiter.
fn match_bank_category(bank_cat: &str, mapping: &CategoryMap) -> Option<String> {
    if mapping.pattern.ends_with('*') {
        let prefix = &mapping.pattern[..mapping.pattern.len() - 1];
        if let Some(suffix) = bank_cat.strip_prefix(prefix) {
            let mut result = mapping.category.clone();

            // Extract subcategory from the wildcard suffix when delimiter is set
            if mapping.subcategory_delimiter.is_some() {
                let sub = suffix.trim();
                if !sub.is_empty() {
                    result = format!("{result} > {sub}");
                }
            }

            return Some(result);
        }
    } else if bank_cat == mapping.pattern {
        return Some(mapping.category.clone());
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_rules() -> Vec<CategorizeRule> {
        vec![
            CategorizeRule {
                pattern: "claude.ai".to_string(),
                category: "Software > AI".to_string(),
            },
            CategorizeRule {
                pattern: "grubhub".to_string(),
                category: "Food > Delivery".to_string(),
            },
        ]
    }

    fn test_mappings() -> Vec<CategoryMap> {
        vec![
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
        ]
    }

    #[test]
    fn config_rule_matches_substring() {
        let result = categorize("CLAUDE.AI SUBSCRIPTION", None, &test_rules(), &[]);
        assert_eq!(result, "Software > AI");
    }

    #[test]
    fn config_rule_case_insensitive() {
        let result = categorize("GrubHub Order #123", None, &test_rules(), &[]);
        assert_eq!(result, "Food > Delivery");
    }

    #[test]
    fn config_rule_takes_priority_over_bank_category() {
        let result = categorize(
            "GRUBHUB",
            Some("Restaurant-Delivery"),
            &test_rules(),
            &test_mappings(),
        );
        assert_eq!(result, "Food > Delivery");
    }

    #[test]
    fn bank_category_wildcard_match() {
        let result = categorize(
            "SOME RESTAURANT",
            Some("Restaurant-Bar & Café"),
            &[],
            &test_mappings(),
        );
        assert_eq!(result, "Food > Restaurants > Bar & Café");
    }

    #[test]
    fn bank_category_exact_match() {
        let result = categorize(
            "WHOLE FOODS",
            Some("Merchandise & Supplies-Groceries"),
            &[],
            &test_mappings(),
        );
        assert_eq!(result, "Food > Groceries");
    }

    #[test]
    fn bank_category_wildcard_without_subcategory() {
        let result = categorize(
            "AMAZON",
            Some("Merchandise & Supplies-Electronics"),
            &[],
            &test_mappings(),
        );
        // Exact match for Groceries takes priority, then wildcard catches Electronics
        assert_eq!(result, "Shopping");
    }

    #[test]
    fn bank_category_first_match_wins() {
        // "Merchandise & Supplies-Groceries" matches exact before wildcard
        let result = categorize(
            "TRADER JOES",
            Some("Merchandise & Supplies-Groceries"),
            &[],
            &test_mappings(),
        );
        assert_eq!(result, "Food > Groceries");
    }

    #[test]
    fn no_match_returns_uncategorized() {
        let result = categorize("RANDOM STORE", None, &[], &[]);
        assert_eq!(result, "Uncategorized");
    }

    #[test]
    fn no_match_with_unrecognized_bank_category() {
        let result = categorize("RANDOM", Some("Unknown-Category"), &[], &test_mappings());
        assert_eq!(result, "Uncategorized");
    }

    #[test]
    fn wildcard_subcategory_with_delimiter() {
        let mappings = vec![CategoryMap {
            pattern: "Restaurant-*".to_string(),
            category: "Food > Restaurants".to_string(),
            subcategory_delimiter: Some("-".to_string()),
        }];
        let result = categorize("DINNER", Some("Restaurant-Fine Dining"), &[], &mappings);
        assert_eq!(result, "Food > Restaurants > Fine Dining");
    }

    #[test]
    fn wildcard_prefix_contains_delimiter() {
        // Regression: when prefix itself contains the delimiter char,
        // subcategory extraction should still use the correct suffix
        let mappings = vec![CategoryMap {
            pattern: "Foo-Bar-*".to_string(),
            category: "Category".to_string(),
            subcategory_delimiter: Some("-".to_string()),
        }];
        let result = categorize("TEST", Some("Foo-Bar-Baz"), &[], &mappings);
        assert_eq!(result, "Category > Baz");
    }

    #[test]
    fn wildcard_no_subcategory_text() {
        let mappings = vec![CategoryMap {
            pattern: "Entertainment-*".to_string(),
            category: "Entertainment".to_string(),
            subcategory_delimiter: None,
        }];
        let result = categorize("NETFLIX", Some("Entertainment-Streaming"), &[], &mappings);
        assert_eq!(result, "Entertainment");
    }
}
