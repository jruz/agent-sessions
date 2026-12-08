use crate::core::audit::scan;
use crate::utils::output::Output;

#[derive(Debug, clap::Args)]
pub struct Arguments {
    #[arg(
        long,
        value_name = "N",
        help = "Nearby events on each side [default: 2]"
    )]
    context: Option<usize>,
    #[arg(long, help = "Output JSON Lines for scripts and agents")]
    jsonl: bool,
    #[arg(value_name = "REF", help = "Event reference copied from search")]
    reference: String,
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("--context and --jsonl require a new event reference")]
    LegacyFlags,
}

#[tracing::instrument(skip_all)]
pub async fn run(arguments: Arguments) -> Output {
    if arguments.reference.starts_with("event:") {
        return event_show(&arguments).await;
    }
    if arguments.context.is_some() || arguments.jsonl {
        return Output {
            text: String::new(),
            diagnostics: vec![Error::LegacyFlags.to_string()],
            success: false,
        };
    }
    super::audit::report(&scan::Query::Show {
        reference: arguments.reference,
    })
    .await
}

async fn event_show(arguments: &Arguments) -> Output {
    use crate::core::events::{scan, view};

    let result = async {
        let session = scan::event_session(&arguments.reference)?;
        let selected = Some(session);
        let (events, diagnostics) = scan::read(None, selected).await?;
        let mut context = arguments.context;
        let count = *context.get_or_insert(2);
        let events = scan::context(events, &arguments.reference, count)?;
        Ok::<_, scan::Error>((events, diagnostics))
    }
    .await;
    match result {
        Ok((events, diagnostics)) => Output {
            text: view::render(&events, arguments.jsonl, false, None),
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
