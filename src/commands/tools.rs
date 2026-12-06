use std::path;

use crate::core::audit::scan;
use crate::utils::output::Output;

#[derive(Debug, clap::Args)]
pub struct Arguments {
    #[arg(long, value_name = "NAME", help = "Executable basename to find")]
    command: String,
    #[arg(
        long,
        value_name = "PATH",
        help = "Match only this recorded project directory"
    )]
    project: Option<path::PathBuf>,
}

#[tracing::instrument(skip_all)]
pub async fn run(arguments: Arguments) -> Output {
    match scan::tools_query(arguments.command, arguments.project) {
        Ok(query) => super::audit::report(&query).await,
        Err(error) => super::audit::failure(&error),
    }
}
