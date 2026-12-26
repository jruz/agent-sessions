use tokio::io::AsyncBufReadExt as _;

use crate::core::{agy, diagnostics, pank, sessions};

pub enum Mode {
    Recover,
    Strict,
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("invalid record envelope")]
    Envelope,
    #[error("invalid JSON record")]
    Json(#[from] serde_json::Error),
}

pub fn text<'value>(value: &'value serde_json::Value, key: &str) -> Option<&'value str> {
    value.get(key)?.as_str()
}

#[tracing::instrument(skip_all)]
pub(in crate::core) async fn read_with_bytes<F>(
    source: &sessions::Source,
    mode: Mode,
    mut callback: F,
) -> Vec<String>
where
    F: FnMut(&serde_json::Value, usize, &[u8], &mut Vec<String>),
{
    if source.agent == sessions::Agent::Pank {
        return read_pank(source, mode, callback).await;
    }
    let path = &source.path;
    let file = match tokio::fs::File::open(path).await {
        Ok(file) => file,
        Err(error) => {
            let name = crate::utils::output::path_text(path);
            return vec![format!("cannot open {name}: {}", error.kind())];
        }
    };
    let mut issues = Vec::new();
    let mut failures = Vec::new();
    if source.agent == sessions::Agent::Agy {
        match agy::session_record(path).await {
            Ok(Some(header)) => emit(&header, 0, &[], &mut callback, &mut failures),
            Ok(None) => (),
            Err(error) => {
                let message = error.to_string();
                issues.push(message);
            }
        }
    }
    let mut reader = tokio::io::BufReader::new(file);
    let mut agy_state = agy::State::default();
    let mut bytes = Vec::new();
    let mut line = 0;
    loop {
        bytes.clear();
        match reader.read_until(b'\n', &mut bytes).await {
            Ok(0) => break,
            Ok(_) => {
                line += 1;
                if bytes.last() == Some(&b'\n') {
                    bytes.pop();
                }
                if bytes.iter().all(u8::is_ascii_whitespace) {
                    continue;
                }
                match parse(&bytes) {
                    Ok(mut value) => {
                        if source.agent == sessions::Agent::Agy {
                            agy::normalize(&mut agy_state, &mut value);
                        }
                        emit(&value, line, &bytes, &mut callback, &mut failures);
                    }
                    Err(error) => {
                        if source.agent == sessions::Agent::Agy {
                            agy::discard_pending(&mut agy_state);
                        }
                        let message = error.to_string();
                        let parser = match error {
                            Error::Json(error) => Some(error),
                            Error::Envelope => None,
                        };
                        failures.push(diagnostics::Record {
                            line,
                            message,
                            parser,
                        });
                    }
                }
            }
            Err(error) => {
                issues.push(format!("cannot read after line {line}: {:?}", error.kind()));
                break;
            }
        }
    }
    drop(reader);
    report(source, mode, failures, issues).await
}

async fn read_pank<F>(source: &sessions::Source, mode: Mode, mut callback: F) -> Vec<String>
where
    F: FnMut(&serde_json::Value, usize, &[u8], &mut Vec<String>),
{
    let path = &source.path;
    let bytes = match tokio::fs::read(path).await {
        Ok(bytes) => bytes,
        Err(error) => {
            let name = crate::utils::output::path_text(path);
            return vec![format!("cannot read {name}: {}", error.kind())];
        }
    };
    let mut failures = Vec::new();
    let mut visit = |value: &serde_json::Value, line, raw: &[u8]| {
        emit(value, line, raw, &mut callback, &mut failures);
    };
    let errors = if path.extension().is_some_and(|ext| ext == "jsonl") {
        pank::journal::read(path, &bytes, &mut visit)
    } else {
        pank::legacy::read(path, &bytes, &mut visit)
    };
    failures.extend(errors);
    let issues = Vec::new();
    report(source, mode, failures, issues).await
}

fn emit<F>(
    value: &serde_json::Value,
    line: usize,
    bytes: &[u8],
    callback: &mut F,
    failures: &mut Vec<diagnostics::Record>,
) where
    F: FnMut(&serde_json::Value, usize, &[u8], &mut Vec<String>),
{
    let mut messages = Vec::new();
    callback(value, line, bytes, &mut messages);
    let records = messages.into_iter().map(|message| diagnostics::Record {
        line,
        message,
        parser: None,
    });
    failures.extend(records);
}

async fn report(
    source: &sessions::Source,
    mode: Mode,
    failures: Vec<diagnostics::Record>,
    mut issues: Vec<String>,
) -> Vec<String> {
    if failures.is_empty() {
        return issues;
    }
    match diagnostics::append(source, &failures).await {
        Ok(()) if matches!(mode, Mode::Recover) => return issues,
        Ok(()) => (),
        Err(error) => issues.push(format!("cannot write error log: {error}")),
    }
    let warnings = failures
        .into_iter()
        .map(|record| format!("line {}: {}", record.line, record.message));
    issues.extend(warnings);
    issues
}

fn parse(bytes: &[u8]) -> Result<serde_json::Value, Error> {
    let value = serde_json::from_slice(bytes)?;
    if text(&value, "type").is_none() {
        return Err(Error::Envelope);
    }
    Ok(value)
}
