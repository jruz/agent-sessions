use crate::core::events::{filter, scan, view};
use crate::utils::output::Output;

pub type Arguments = filter::Arguments;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Filter(#[from] filter::Error),
    #[error(transparent)]
    Scan(#[from] scan::Error),
}

async fn search(arguments: Arguments) -> Result<Output, Error> {
    let filter = filter::prepare(arguments)?;
    let session = filter.arguments.session.as_deref();
    let (events, mut diagnostics) = scan::read(filter.arguments.agent, session).await?;
    let mut matched = Vec::new();
    for event in events {
        match filter::matches(&event, &filter) {
            Ok(true) => matched.push(event),
            Ok(false) => (),
            Err(error) => {
                let diagnostic = format!("{}: {error}", event.reference);
                diagnostics.push(diagnostic);
            }
        }
    }
    let query = filter.arguments.query.as_deref();
    let text = view::render(&matched, filter.arguments.jsonl, true, query);
    Ok(Output {
        text,
        diagnostics,
        success: true,
    })
}

#[tracing::instrument(skip_all)]
pub async fn run(arguments: Arguments) -> Output {
    match search(arguments).await {
        Ok(output) => output,
        Err(error) => Output {
            text: String::new(),
            diagnostics: vec![error.to_string()],
            success: false,
        },
    }
}
