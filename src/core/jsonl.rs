use std::path;

use tokio::io::AsyncBufReadExt as _;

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
        match reader.read_until(b'\n', &mut bytes).await {
            Ok(0) => break,
            Ok(_) => {
                line += 1;
                if bytes.last() == Some(&b'\n') {
                    bytes.pop();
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

fn parse(bytes: &[u8]) -> Result<serde_json::Value, Error> {
    let value = serde_json::from_slice(bytes)?;
    if text(&value, "type").is_none() {
        return Err(Error::Envelope);
    }
    Ok(value)
}
