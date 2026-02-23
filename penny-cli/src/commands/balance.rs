use clap::Args;

#[derive(Args)]
pub struct BalanceArgs {
    /// Filter by account name
    #[arg(long, short)]
    pub account: Option<String>,
}

pub fn run(_args: &BalanceArgs, _verbose: bool) -> anyhow::Result<()> {
    println!("balance not yet implemented");
    Ok(())
}
