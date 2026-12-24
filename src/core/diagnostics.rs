use std::{env, io, path};

use tokio::io::AsyncWriteExt as _;

use crate::core::sessions;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("neither XDG_STATE_HOME nor HOME specifies an absolute state directory")]
    MissingStateDirectory,
    #[error(transparent)]
    Time(#[from] time::error::Format),
}

pub struct Record {
    pub line: usize,
    pub message: String,
    pub parser: Option<serde_json::Error>,
}

fn state_directory() -> Result<path::PathBuf, Error> {
    if let Some(state) = env::var_os("XDG_STATE_HOME").map(path::PathBuf::from)
        && state.is_absolute()
    {
        return Ok(state);
    }
    if let Some(home) = env::var_os("HOME").map(path::PathBuf::from)
        && home.is_absolute()
    {
        let state = home.join(".local/state");
        return Ok(state);
    }
    Err(Error::MissingStateDirectory)
}

#[tracing::instrument(skip_all)]
pub async fn append(source: &sessions::Source, records: &[Record]) -> Result<(), Error> {
    let application = env!("CARGO_PKG_NAME");
    let directory = state_directory()?.join(application);
    tokio::fs::create_dir_all(&directory).await?;
    let path = directory.join("errors.jsonl");
    let mut log = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
        .await?;
    let now = time::OffsetDateTime::now_utc();
    let timestamp = now.format(&time::format_description::well_known::Rfc3339)?;
    for record in records {
        let entry = serde_json::json!({
            "timestamp": timestamp,
            "level": "ERROR",
            "application": application,
            "version": env!("CARGO_PKG_VERSION"),
            "revision": env!("REVISION"),
            "event": "record-failure",
            "agent": sessions::label(source.agent),
            "session": source.reference,
            "line": record.line,
            "message": record.message,
            "column": record.parser.as_ref().map(serde_json::Error::column),
            "cause": record.parser.as_ref().map(ToString::to_string),
        });
        let mut line = serde_json::to_vec(&entry)?;
        line.push(b'\n');
        log.write_all(&line).await?;
    }
    log.flush().await?;
    Ok(())
}
