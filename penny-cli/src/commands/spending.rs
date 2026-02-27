use clap::Args;

#[derive(Args)]
pub struct SpendingArgs {
    /// Month to show (YYYY-MM)
    #[arg(long)]
    pub month: Option<String>,

    /// Filter by category
    #[arg(long)]
    pub category: Option<String>,

    /// Show all time
    #[arg(long)]
    pub all: bool,
}

pub fn run(
    _args: &SpendingArgs,
    _config: &penny_core::config::Config,
    _verbose: bool,
) -> anyhow::Result<()> {
    println!("spending not yet implemented");
    Ok(())
}
