#[derive(Debug, thiserror::Error)]
pub enum PennyError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("import error: {0}")]
    Import(String),
    #[error("config error: {0}")]
    Config(String),
    #[error("budget error: {0}")]
    Budget(String),
    #[error("goal error: {0}")]
    Goal(String),
}
