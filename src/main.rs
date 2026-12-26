mod commands;
mod core;
mod libs;
mod utils;

use std::process::ExitCode;

use clap::Parser as _;
use commands::{conversation, event, list, read, search, tools, version};
use utils::output::Output;

#[derive(Debug, clap::Parser)]
#[command(version = version::text(), about = "Search saved coding-agent conversations and tool calls")]
struct Arguments {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, clap::Subcommand)]
enum Command {
    #[command(
        about = "Read a conversation by session UUID, optionally filtered by agent (also accepts numeric Pank IDs)"
    )]
    Conversation(conversation::Arguments),
    #[command(about = "Inspect a message or tool call with nearby context")]
    Event(event::Arguments),
    #[command(about = "List recent conversations in the current directory, newest first")]
    List(list::Arguments),
    #[command(
        about = "Read a conversation by session UUID or reference, short ID, or numeric Pank ID"
    )]
    Read(read::Arguments),
    #[command(
        about = "Find conversations and tool calls",
        after_help = "Examples:\n  agent-sessions search 'authentication bug'\n  agent-sessions search --command chrome-cli\n  agent-sessions search --status error\n  agent-sessions search --command chrome-cli --status error\n\nCopy an event reference into event, or a session reference into read."
    )]
    Search(search::Arguments),
    #[command(about = "Find command usage (prefer search --command)")]
    Tools(tools::Arguments),
    #[command(about = "Show version and build metadata")]
    Version,
}

async fn run(command: Command) -> Output {
    match command {
        Command::Conversation(arguments) => conversation::run(arguments).await,
        Command::Search(arguments) => search::run(arguments).await,
        Command::List(arguments) => list::run(arguments).await,
        Command::Read(arguments) => read::run(arguments).await,
        Command::Tools(arguments) => tools::run(arguments).await,
        Command::Event(arguments) => event::run(arguments).await,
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
