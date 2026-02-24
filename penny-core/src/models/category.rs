#[derive(Debug)]
pub struct Category {
    pub id: i64,
    pub name: String,
    /// References parent category for hierarchy (e.g. "Food" is parent of "Restaurants").
    pub parent_id: Option<i64>,
    /// Denormalized path like "Food > Restaurants" for display and queries.
    pub full_path: String,
}
