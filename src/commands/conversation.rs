use std::io::IsTerminal as _;

use crate::core::conversation::session;
use crate::core::sessions::Agent;
use crate::utils::output::Output;

#[derive(Debug, clap::Args)]
pub struct Arguments {
    #[arg(long, value_enum)]
    agent: Option<Agent>,
    #[arg(long, value_name = "SESSION_ID", value_parser = session::parse_id)]
    session: session::Id,
}

#[tracing::instrument(skip_all)]
pub async fn run(arguments: Arguments) -> Output {
    let mut issues = Vec::new();
    let no_color = std::env::var_os("NO_COLOR");
    let color = std::io::stdout().is_terminal()
        && no_color.as_deref().is_none_or(std::ffi::OsStr::is_empty);
    let result = session::read(arguments.agent, &arguments.session, &mut issues, color).await;
    issues.sort_unstable();
    let mut diagnostics: Vec<_> = issues
        .into_iter()
        .map(|issue| format!("warning: {issue}"))
        .collect();
    match result {
        Ok(text) => Output {
            diagnostics,
            success: true,
            text,
        },
        Err(error) => {
            diagnostics.push(format!("error: {error}"));
            Output {
                diagnostics,
                success: false,
                text: String::new(),
            }
        }
    }
}
