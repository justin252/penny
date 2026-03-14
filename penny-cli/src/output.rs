use serde::Serialize;

#[allow(dead_code)] // no_color plumbing – no color output yet
pub struct Output {
    pub json: bool,
    pub quiet: bool,
    pub no_color: bool,
}

impl Output {
    /// Print structured data as JSON (stdout) or run the human-readable formatter.
    pub fn print_data<T: Serialize>(&self, data: &T, human: impl FnOnce()) {
        if self.json {
            println!(
                "{}",
                serde_json::to_string_pretty(data).expect("JSON serialization failed")
            );
        } else {
            human();
        }
    }

    /// Print a message to stderr (suppressed by --quiet).
    pub fn message(&self, msg: &str) {
        if !self.quiet && !self.json {
            eprintln!("{msg}");
        }
    }
}
