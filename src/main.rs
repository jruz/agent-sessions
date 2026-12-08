mod commands;
mod core;
mod libs;
mod utils;

use std::process::ExitCode;

use clap::Parser as _;
use commands::{conversation, show, tools, version};
use utils::output::Output;

#[derive(Debug, clap::Parser)]
#[command(version = version::text(), about = "Read local coding-agent conversations and audit tool use")]
struct Arguments {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, clap::Subcommand)]
enum Command {
    #[command(about = "Read user and assistant messages from a local session")]
    Conversation(conversation::Arguments),
    #[command(about = "Show recorded shell source for nearby requests")]
    Show(show::Arguments),
    #[command(about = "Find recorded executable requests")]
    Tools(tools::Arguments),
    #[command(about = "Show version and build metadata")]
    Version,
}

async fn run(command: Command) -> Output {
    match command {
        Command::Conversation(arguments) => conversation::run(arguments).await,
        Command::Tools(arguments) => tools::run(arguments).await,
        Command::Show(arguments) => show::run(arguments).await,
        Command::Version => version::run(),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let arguments = Arguments::parse();
    let Some(command) = arguments.command else {
        return ExitCode::SUCCESS;
    };
    let output = run(command).await;
    for diagnostic in &output.diagnostics {
        eprintln!("{diagnostic}");
    }
    print!("{}", output.text);
    if output.success {
        return ExitCode::SUCCESS;
    }
    ExitCode::FAILURE
}
