use crate::core::events::{model, scan, view};
use crate::utils::output::Output;

#[derive(Debug, clap::Args)]
pub struct Arguments {
    #[arg(long, help = "Include tool inputs, outputs, and outcomes")]
    include_tools: bool,
    #[arg(long, help = "Output JSON Lines for scripts and agents")]
    jsonl: bool,
    #[arg(
        value_name = "SESSION_REF",
        help = "Session reference copied from search"
    )]
    session: String,
}

#[tracing::instrument(skip_all)]
pub async fn run(arguments: Arguments) -> Output {
    let session = arguments.session.as_str();
    let selected = Some(session);
    match scan::read(None, selected).await {
        Ok((events, diagnostics)) => {
            let events: Vec<_> = events
                .into_iter()
                .filter(|event| {
                    arguments.include_tools
                        || matches!(event.content, model::Content::Message { .. })
                })
                .collect();
            Output {
                text: view::render(&events, arguments.jsonl, false, None),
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
