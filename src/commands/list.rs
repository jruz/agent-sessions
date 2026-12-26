use std::{num::NonZeroUsize, path::PathBuf};

use crate::core::conversation::list;
use crate::core::sessions::Agent;
use crate::utils::output::Output;

#[derive(Debug, clap::Args)]
pub struct Arguments {
    #[arg(long, value_enum, help = "List only this agent")]
    agent: Option<Agent>,
    #[arg(long, conflicts_with = "project", help = "List across all projects")]
    all: bool,
    #[arg(long, help = "Output JSON Lines for scripts and agents")]
    jsonl: bool,
    #[arg(
        long,
        value_name = "N",
        default_value_t = 20,
        help = "Show the N most recent conversations (0 for no limit)"
    )]
    limit: usize,
    #[arg(
        long,
        value_name = "PATH",
        default_value = ".",
        help = "List only this project directory"
    )]
    project: PathBuf,
}

#[tracing::instrument(skip_all)]
pub async fn run(arguments: Arguments) -> Output {
    let path = arguments.project.as_path();
    let project = (!arguments.all).then_some(path);
    let limit = NonZeroUsize::new(arguments.limit);
    match list::recent(arguments.agent, project, limit, arguments.jsonl).await {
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
