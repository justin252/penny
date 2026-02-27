#[derive(Debug, thiserror::Error)]
pub enum PennyError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("import error: {0}")]
    Import(String),
    #[error("config error: {0}")]
    Config(String),
    #[error("{0}")]
    Reimbursement(String),
}
