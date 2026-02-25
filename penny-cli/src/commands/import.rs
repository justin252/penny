use clap::Args;

#[derive(Args)]
pub struct ImportArgs {
    /// CSV file to import
    pub file: String,

    /// Bank format name
    #[arg(long)]
    pub format: String,

    /// Account name
    #[arg(long, short)]
    pub account: Option<String>,

    /// Account type (for new accounts)
    #[arg(long)]
    pub account_type: Option<String>,

    /// Preview without writing to DB
    #[arg(long)]
    pub dry_run: bool,
}

pub fn run(
    args: &ImportArgs,
    _config: &penny_core::config::Config,
    _verbose: bool,
) -> anyhow::Result<()> {
    println!("import not yet implemented");
    println!("  file: {}", args.file);
    println!("  format: {}", args.format);
    Ok(())
}
