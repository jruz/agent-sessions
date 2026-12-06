use crate::core::audit::scan;
use crate::utils::output::Output;

#[derive(Debug, clap::Args)]
pub struct Arguments {
    #[arg(value_name = "REF")]
    reference: String,
}

#[tracing::instrument(skip_all)]
pub async fn run(arguments: Arguments) -> Output {
    super::audit::report(&scan::Query::Show {
        reference: arguments.reference,
    })
    .await
}
