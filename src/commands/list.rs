use std::{num::NonZeroUsize, path::PathBuf};

use crate::core::conversation::list;
use crate::core::sessions::Agent;
use crate::utils::output::Output;

#[derive(Debug, clap::Args)]
pub struct Arguments {
    #[arg(long, value_enum, help = "List only this agent")]
    agent: Option<Agent>,
    #[arg(long, help = "Output JSON Lines for scripts and agents")]
    jsonl: bool,
    #[arg(long, value_name = "N", help = "Show the N most recent conversations")]
    limit: Option<NonZeroUsize>,
    #[arg(long, value_name = "PATH", help = "List only this project directory")]
    project: Option<PathBuf>,
}

#[tracing::instrument(skip_all)]
pub async fn run(arguments: Arguments) -> Output {
    let project = arguments.project.as_deref();
    match list::recent(arguments.agent, project, arguments.limit, arguments.jsonl).await {
        Ok((text, diagnostics)) => Output {
            text,
            diagnostics,
            success: true,
        },
        Err(error) => Output {
            text: String::new(),
            diagnostics: vec![error.to_string()],
            success: false,
        },
    }
}
