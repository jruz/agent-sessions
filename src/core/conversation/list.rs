use std::{num::NonZeroUsize, path};

use crate::core::audit::provider;
use crate::core::conversation::messages;
use crate::core::events::{filter, view};
use crate::core::{jsonl, sessions};
use crate::utils::output;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Filter(#[from] filter::Error),
    #[error(transparent)]
    Home(#[from] sessions::Error),
    #[error(transparent)]
    Time(#[from] time::error::Format),
}

#[derive(Default)]
struct Summary {
    activity: Option<time::OffsetDateTime>,
    first: Option<String>,
    has_message: bool,
    project: Option<path::PathBuf>,
}

struct Conversation {
    agent: sessions::Agent,
    reference: String,
    summary: Summary,
}

fn record(
    summary: &mut Summary,
    agent: sessions::Agent,
    value: &serde_json::Value,
    issues: &mut Vec<String>,
) {
    if summary.project.is_none() {
        summary.project = provider::project(agent, value).map(output::normalize_path);
    }
    if let Some(raw) = jsonl::text(value, "timestamp") {
        match filter::instant(raw) {
            Ok(instant) => {
                let recorded = Some(instant);
                summary.activity = summary.activity.max(recorded);
            }
            Err(error) => {
                let message = error.to_string();
                issues.push(message);
            }
        }
    }
    if summary.first.is_none()
        && let Some(message) = messages::decode(agent, value)
    {
        summary.has_message = true;
        if matches!(messages::role(&message), messages::Role::User) {
            let body = messages::body(&message);
            summary.first = Some(body);
        }
    }
}

async fn summarize(source: sessions::Source) -> (Conversation, Vec<String>) {
    let mut summary = Summary::default();
    let issues =
        jsonl::read_with_bytes(&source, jsonl::Mode::Recover, |value, _, _, diagnostics| {
            record(&mut summary, source.agent, value, diagnostics);
        })
        .await;
    let conversation = Conversation {
        agent: source.agent,
        reference: source.reference,
        summary,
    };
    (conversation, issues)
}

async fn collect(
    sources: impl Iterator<Item = sessions::Source>,
    project: Option<&path::Path>,
    issues: &mut Vec<String>,
) -> Vec<Conversation> {
    let mut pending = sources;
    let mut tasks = tokio::task::JoinSet::new();
    let mut conversations = Vec::new();
    loop {
        while tasks.len() < 8 {
            let Some(source) = pending.next() else { break };
            let task = summarize(source);
            tokio::task::JoinSet::spawn(&mut tasks, task);
        }
        let Some(result) = tasks.join_next().await else {
            break;
        };
        match result {
            Ok((conversation, diagnostics)) => {
                let reference = &conversation.reference;
                let diagnostics = diagnostics
                    .into_iter()
                    .map(|message| format!("{reference}: {message}"));
                issues.extend(diagnostics);
                let summary = &conversation.summary;
                if summary.has_message
                    && project.is_none_or(|path| summary.project.as_deref() == Some(path))
                {
                    conversations.push(conversation);
                }
            }
            Err(error) => {
                let message = format!("transcript reader task failed: {error}");
                issues.push(message);
            }
        }
    }
    conversations.sort_by(|left, right| {
        right
            .summary
            .activity
            .cmp(&left.summary.activity)
            .then_with(|| left.reference.cmp(&right.reference))
    });
    conversations
}

fn short_id<'id>(reference: &'id str, references: &[String]) -> &'id str {
    for (length, _) in reference.char_indices().skip(8) {
        let Some(prefix) = reference.get(..length) else {
            continue;
        };
        if !sessions::short_id(prefix) {
            continue;
        }
        let start = references.partition_point(|other| other.as_str() < prefix);
        if references
            .get(start + 1)
            .is_none_or(|next| !next.starts_with(prefix))
        {
            return prefix;
        }
    }
    reference
}

fn preview(text: &str) -> String {
    let mut characters = text.chars().map(|character| {
        if character.is_whitespace() {
            ' '
        } else {
            character
        }
    });
    let mut line = characters.by_ref().take(100).collect::<String>();
    if characters.next().is_some() {
        line.push('\u{2026}');
    }
    view::escape(&line)
}

fn render(conversation: &Conversation, id: &str, jsonl: bool) -> Result<String, Error> {
    let summary = &conversation.summary;
    let agent = sessions::label(conversation.agent);
    let time = summary
        .activity
        .map(|value| value.format(&time::format_description::well_known::Rfc3339))
        .transpose()?;
    let project = summary.project.as_ref().map(|path| path.to_string_lossy());
    if jsonl {
        let row = serde_json::json!({
            "agent": agent, "id": id, "session": conversation.reference,
            "project": project, "time": time, "first_message": summary.first,
        });
        return Ok(format!("{row}\n"));
    }
    let date = match time {
        Some(value) => value,
        None => "unknown".to_string(),
    };
    let path = match &summary.project {
        Some(path) => output::path_text(path),
        None => "unknown".to_string(),
    };
    let first = match &summary.first {
        Some(body) => preview(body),
        None => "(no user message)".to_string(),
    };
    Ok(format!(
        "{date:<30}  {agent:<6}  {id:<8}  {path}  {first}\n"
    ))
}

pub async fn recent(
    agent: Option<sessions::Agent>,
    project: Option<&path::Path>,
    limit: Option<NonZeroUsize>,
    jsonl: bool,
) -> Result<(String, Vec<String>), Error> {
    let project = project.map(filter::project_path).transpose()?;
    let mut issues = Vec::new();
    let sources = sessions::sources(None, &mut issues).await?;
    let mut references: Vec<_> = sources
        .iter()
        .map(|source| source.reference.clone())
        .collect();
    references.sort_unstable();
    let selected = sources
        .into_iter()
        .filter(|source| agent.is_none_or(|agent| source.agent == agent));
    let project = project.as_deref();
    let mut conversations = collect(selected, project, &mut issues).await;
    if let Some(count) = limit {
        let count = count.get();
        conversations.truncate(count);
    }
    let mut text = String::new();
    if !jsonl && !conversations.is_empty() {
        text.push_str(
            "LAST ACTIVITY                   AGENT   ID        PROJECT  FIRST USER MESSAGE\n",
        );
    }
    for conversation in conversations {
        let id = short_id(&conversation.reference, &references);
        let line = render(&conversation, id, jsonl)?;
        text.push_str(&line);
    }
    Ok((text, issues))
}
