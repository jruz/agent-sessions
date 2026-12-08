use std::path;

use crate::core::sessions;

#[derive(Clone, Copy, PartialEq, Eq, Debug, clap::ValueEnum)]
pub enum Status {
    Error,
    Success,
    Unknown,
}

pub enum Content {
    Message {
        role: crate::core::conversation::messages::Role,
        text: String,
    },
    Tool {
        tool: String,
        input: String,
        output: Option<String>,
        status: Status,
        command: Option<String>,
    },
}

pub struct Event {
    pub agent: sessions::Agent,
    pub content: Content,
    pub project: Option<path::PathBuf>,
    pub reference: String,
    pub session: String,
    pub time: Option<String>,
}

pub fn status_name(status: Status) -> &'static str {
    match status {
        Status::Success => "success",
        Status::Error => "error",
        Status::Unknown => "unknown",
    }
}
