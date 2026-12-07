use std::{io, path};

use tokio::io::AsyncBufReadExt as _;

const RECORD_LIMIT: usize = 1024 * 1024;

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
pub async fn read<F>(path: &path::Path, mut callback: F) -> Vec<String>
where
    F: FnMut(&serde_json::Value, usize),
{
    read_with_bytes(path, |value, line, _, _| callback(value, line)).await
}

#[tracing::instrument(skip_all)]
pub(in crate::core) async fn read_with_bytes<F>(path: &path::Path, mut callback: F) -> Vec<String>
where
    F: FnMut(&serde_json::Value, usize, &[u8], &mut Vec<String>),
{
    let file = match tokio::fs::File::open(path).await {
        Ok(file) => file,
        Err(error) => {
            let name = crate::utils::output::path_text(path);
            return vec![format!("cannot open {name}: {}", error.kind())];
        }
    };
    let mut issues = Vec::new();
    let mut reader = tokio::io::BufReader::new(file);
    let mut bytes = Vec::new();
    let mut line = 0;
    loop {
        bytes.clear();
        match read_record(&mut reader, &mut bytes).await {
            Ok(None) => break,
            Ok(Some(oversized)) => {
                line += 1;
                if oversized {
                    issues.push(format!("line {line}: record exceeds {RECORD_LIMIT} bytes"));
                    continue;
                }
                if !bytes.iter().all(u8::is_ascii_whitespace) {
                    match parse(&bytes) {
                        Ok(value) => callback(&value, line, &bytes, &mut issues),
                        Err(error) => issues.push(format!("line {line}: {error}")),
                    }
                }
            }
            Err(error) => {
                issues.push(format!("cannot read after line {line}: {:?}", error.kind()));
                break;
            }
        }
    }
    issues
}

async fn read_record(
    reader: &mut tokio::io::BufReader<tokio::fs::File>,
    bytes: &mut Vec<u8>,
) -> io::Result<Option<bool>> {
    let mut oversized = false;
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() {
            let status = (oversized || !bytes.is_empty()).then_some(oversized);
            return Ok(status);
        }
        let newline = chunk.iter().position(|byte| *byte == b'\n');
        let length = match newline {
            Some(end) => end,
            None => chunk.len(),
        };
        if !oversized && let Some(part) = chunk.get(..length) {
            if bytes.len() + part.len() <= RECORD_LIMIT {
                bytes.extend_from_slice(part);
            } else {
                oversized = true;
            }
        }
        let terminated = newline.is_some();
        let delimiter = usize::from(terminated);
        reader.consume(length + delimiter);
        if terminated {
            break;
        }
    }
    let status = Some(oversized);
    Ok(status)
}

fn parse(bytes: &[u8]) -> Result<serde_json::Value, Error> {
    let value = serde_json::from_slice(bytes)?;
    if text(&value, "type").is_none() {
        return Err(Error::Envelope);
    }
    Ok(value)
}
