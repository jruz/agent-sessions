use crate::core::events::{model, scan, view};
use crate::core::sessions::Agent;
use crate::utils::output::Output;

#[derive(Debug, clap::Args)]
pub struct Arguments {
    #[arg(long, value_enum, help = "Read only this agent")]
    agent: Option<Agent>,
    #[arg(
        long,
        help = "Show event metadata and, with --include-tools, successful tool output"
    )]
    full: bool,

    #[arg(
        long,
        help = "Include tool inputs, outputs, and outcomes (successful outputs require --full)"
    )]
    include_tools: bool,
    #[arg(
        long,
        help = "Output JSON Lines for scripts and agents (role and text only for compact messages)"
    )]
    jsonl: bool,
    #[arg(
        value_name = "SESSION_REF",
        help = "Session UUID or reference copied from search, short ID from list, or numeric Pank ID"
    )]
    session: String,
}

#[tracing::instrument(skip_all)]
pub async fn run(arguments: Arguments) -> Output {
    let session = arguments.session.as_str();
    match scan::read_session(arguments.agent, session).await {
        Ok((events, diagnostics)) => {
            let events: Vec<_> = events
                .into_iter()
                .filter(|event| {
                    arguments.include_tools
                        || matches!(event.content, model::Content::Message { .. })
                })
                .collect();
            let text = if arguments.full {
                view::render(&events, arguments.jsonl)
            } else {
                view::render_session(&events, arguments.jsonl)
            };
            Output {
                text,
                diagnostics,
                success: true,
            }
        }
        Err(error) => Output {
            text: String::new(),
            diagnostics: vec![error.to_string()],
            success: false,
        },
    }
}
