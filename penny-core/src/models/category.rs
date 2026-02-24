pub struct Category {
    pub id: i64,
    pub name: String,
    pub parent_id: Option<i64>,
    pub full_path: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_level_category() {
        let cat = Category {
            id: 1,
            name: "Shopping".to_string(),
            parent_id: None,
            full_path: "Shopping".to_string(),
        };

        assert_eq!(cat.name, "Shopping");
        assert_eq!(cat.parent_id, None);
        assert_eq!(cat.full_path, "Shopping");
    }

    #[test]
    fn nested_category() {
        let cat = Category {
            id: 2,
            name: "Restaurants".to_string(),
            parent_id: Some(1),
            full_path: "Food > Restaurants".to_string(),
        };

        assert_eq!(cat.parent_id, Some(1));
        assert_eq!(cat.full_path, "Food > Restaurants");
    }
}
