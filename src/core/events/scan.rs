use crate::core::conversation::session;
use crate::core::events::{decode, model};
use crate::core::sessions;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Home(#[from] sessions::Error),
    #[error("session not found or ambiguous")]
    NotFound,
    #[error("invalid event reference")]
    Reference,
    #[error(transparent)]
    Resolution(#[from] session::Error),
    #[error("invalid session reference")]
    Session,
    #[error("event reference not found or stale")]
    Stale,
}

pub fn digest(text: &str) -> bool {
    text.len() == 64 && sessions::hexadecimal(text)
}

pub fn event_session(reference: &str) -> Result<&str, Error> {
    let mut parts = reference.split(':');
    if parts.next() != Some("event") {
        return Err(Error::Reference);
    }
    let session = parts
        .next()
        .filter(|part| digest(part))
        .ok_or(Error::Reference)?;
    for _coordinate in ["line", "event"] {
        if !parts
            .next()
            .is_some_and(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        {
            return Err(Error::Reference);
        }
    }
    if !parts.next().is_some_and(digest) || parts.next().is_some() {
        return Err(Error::Reference);
    }
    Ok(session)
}

#[tracing::instrument(skip_all)]
pub async fn read(
    agent: Option<sessions::Agent>,
    selected: Option<&str>,
) -> Result<(Vec<model::Event>, Vec<String>), Error> {
    read_events(agent, selected, false).await
}

async fn read_events(
    agent: Option<sessions::Agent>,
    selected: Option<&str>,
    required: bool,
) -> Result<(Vec<model::Event>, Vec<String>), Error> {
    let short = required && selected.is_some_and(sessions::short_id);
    if !short && selected.is_some_and(|session| !digest(session)) {
        return Err(Error::Session);
    }
    let mut issues = Vec::new();
    let scope = if short { None } else { agent };
    let mut sources = sessions::sources(scope, &mut issues).await?;
    if short && !issues.is_empty() {
        let diagnostics = issues.join("; ");
        let error = session::Error::Discovery(diagnostics);
        let failure = Error::Resolution(error);
        return Err(failure);
    }
    if let Some(reference) = selected {
        sources.retain(|source| source.reference.starts_with(reference));
    }
    sources.sort_by(|left, right| left.path.cmp(&right.path));
    if selected.is_some() && sources.len() > 1 {
        return Err(Error::NotFound);
    }
    if short
        && sources
            .iter()
            .any(|source| agent.is_some_and(|filter| source.agent != filter))
    {
        return Err(Error::NotFound);
    }
    if selected.is_some() && sources.is_empty() && (required || agent.is_none()) {
        return Err(Error::NotFound);
    }
    let mut pending = sources.into_iter();
    let mut tasks = tokio::task::JoinSet::new();
    let mut transcripts = Vec::new();
    let mut index: usize = 0;
    loop {
        while tasks.len() < 8 {
            let Some(source) = pending.next() else {
                break;
            };
            let order = index;
            index += 1;
            tokio::task::JoinSet::spawn(&mut tasks, async move {
                let (events, diagnostics) = decode::read(&source).await;
                (order, source.reference, events, diagnostics)
            });
        }
        let Some(result) = tasks.join_next().await else {
            break;
        };
        match result {
            Ok(transcript) => transcripts.push(transcript),
            Err(error) => {
                let diagnostic = format!("transcript reader task failed: {error}");
                issues.push(diagnostic);
            }
        }
    }
    transcripts.sort_by_key(|(order, _, _, _)| *order);
    let mut events = Vec::new();
    for (_, session, transcript, diagnostics) in transcripts {
        events.extend(transcript);
        let diagnostics = diagnostics
            .into_iter()
            .map(|message| format!("{session}: {message}"));
        issues.extend(diagnostics);
    }
    Ok((events, issues))
}

#[tracing::instrument(skip_all)]
pub async fn read_session(
    agent: Option<sessions::Agent>,
    selected: &str,
) -> Result<(Vec<model::Event>, Vec<String>), Error> {
    if digest(selected) || sessions::short_id(selected) {
        let reference = Some(selected);
        return read_events(agent, reference, true).await;
    }
    let id = session::parse_id(selected)?;
    let mut issues = Vec::new();
    let source = session::resolve(agent, &id, &mut issues).await?;
    let verified = decode::read_verified(&source, &id).await?;
    Ok(verified)
}

pub fn context(
    events: Vec<model::Event>,
    reference: &str,
    count: usize,
) -> Result<Vec<model::Event>, Error> {
    let focus = events
        .iter()
        .position(|event| event.reference == reference)
        .ok_or(Error::Stale)?;
    let neighbors = events
        .into_iter()
        .enumerate()
        .filter(|(index, _)| index.abs_diff(focus) <= count)
        .map(|(_, event)| event)
        .collect();
    Ok(neighbors)
}
