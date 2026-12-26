use std::{env, io, path};

use crate::core::events::model::{Content, Event, Status};
use crate::libs::shell;

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub enum Scope {
    All,
    Conversations,
    Inputs,
    Outputs,
    Tools,
}

#[derive(Debug, clap::Args)]
pub struct Arguments {
    #[arg(long, value_enum, help = "Search only this agent")]
    pub agent: Option<crate::core::sessions::Agent>,
    #[arg(
        long,
        value_name = "NAME",
        help = "Find calls invoking this executable"
    )]
    pub command: Option<String>,
    #[arg(long, help = "Output JSON Lines for scripts and agents")]
    pub jsonl: bool,
    #[arg(long, value_name = "PATH", help = "Search only this project directory")]
    pub project: Option<path::PathBuf>,
    #[arg(help = "Literal, case-sensitive text to find; omit to use filters alone")]
    pub query: Option<String>,
    #[arg(
        long = "in",
        value_enum,
        default_value = "all",
        help = "Choose which text to search"
    )]
    pub scope: Scope,
    #[arg(
        long,
        value_name = "SESSION_REF",
        help = "Search one session by UUID, full reference, short ID, or numeric Pank ID"
    )]
    pub session: Option<String>,
    #[arg(
        long,
        value_name = "RFC3339",
        help = "Include events at or after this time"
    )]
    pub since: Option<String>,
    #[arg(long, value_enum, help = "Filter tool calls by outcome")]
    pub status: Option<Status>,
    #[arg(
        long,
        value_name = "NAME",
        help = "Match an exact tool name, such as bash or Bash"
    )]
    pub tool: Option<String>,
    #[arg(
        long,
        value_name = "RFC3339",
        help = "Include events at or before this time"
    )]
    pub until: Option<String>,
}

pub struct Filter {
    pub arguments: Arguments,
    pub since: Option<time::OffsetDateTime>,
    pub until: Option<time::OffsetDateTime>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("provide a bare executable name")]
    Command,
    #[error("cannot resolve current directory")]
    Directory(#[from] io::Error),
    #[error("since must not be after until")]
    Range,
    #[error(transparent)]
    Shell(#[from] shell::Error),
    #[error("invalid RFC3339 timestamp")]
    Time(#[from] time::error::Parse),
}

pub fn instant(raw: &str) -> Result<time::OffsetDateTime, Error> {
    let parsed = time::OffsetDateTime::parse(raw, &time::format_description::well_known::Rfc3339)?;
    Ok(parsed)
}

pub fn project_path(project: &path::Path) -> Result<path::PathBuf, Error> {
    let absolute = if project.is_absolute() {
        project.to_path_buf()
    } else {
        env::current_dir()?.join(project)
    };
    let normalized = crate::utils::output::normalize_path(&absolute);
    Ok(normalized)
}

pub fn prepare(mut arguments: Arguments) -> Result<Filter, Error> {
    let since = arguments.since.as_deref().map(instant).transpose()?;
    let until = arguments.until.as_deref().map(instant).transpose()?;
    if matches!((since, until), (Some(start), Some(end)) if start > end) {
        return Err(Error::Range);
    }
    if let Some(command) = &arguments.command
        && (command.is_empty()
            || command.contains('/')
            || command
                .chars()
                .any(|ch| ch.is_control() || ch.is_whitespace()))
    {
        return Err(Error::Command);
    }
    arguments.project = arguments.project.as_deref().map(project_path).transpose()?;
    Ok(Filter {
        arguments,
        since,
        until,
    })
}

pub fn matches(event: &Event, filter: &Filter) -> Result<bool, Error> {
    let arguments = &filter.arguments;
    if arguments
        .project
        .as_ref()
        .is_some_and(|project| event.project.as_ref() != Some(project))
    {
        return Ok(false);
    }
    if filter.since.is_some() || filter.until.is_some() {
        let Some(timestamp) = event.time.as_deref() else {
            return Ok(false);
        };
        let timestamp = instant(timestamp)?;
        if filter.since.is_some_and(|start| timestamp < start)
            || filter.until.is_some_and(|end| timestamp > end)
        {
            return Ok(false);
        }
    }
    let contains = |text: &str| {
        arguments
            .query
            .as_ref()
            .is_none_or(|query| text.contains(query))
    };
    match &event.content {
        Content::Message { text, .. } => Ok(arguments.tool.is_none()
            && arguments.command.is_none()
            && arguments.status.is_none()
            && matches!(arguments.scope, Scope::All | Scope::Conversations)
            && contains(text)),
        Content::Tool {
            tool,
            input,
            output,
            status,
            command,
        } => {
            if matches!(arguments.scope, Scope::Conversations)
                || arguments.tool.as_ref().is_some_and(|name| tool != name)
                || arguments.status.is_some_and(|expected| *status != expected)
            {
                return Ok(false);
            }
            if let Some(expected) = &arguments.command {
                let Some(command) = command else {
                    return Ok(false);
                };
                if !shell::invocations(command)?
                    .iter()
                    .any(|invocation| invocation.name == *expected)
                {
                    return Ok(false);
                }
            }
            let found = match arguments.scope {
                Scope::Inputs => contains(input),
                Scope::Outputs => output.as_deref().is_some_and(contains),
                Scope::All | Scope::Tools => {
                    contains(input) || output.as_deref().is_some_and(contains)
                }
                Scope::Conversations => false,
            };
            Ok(found)
        }
    }
}
