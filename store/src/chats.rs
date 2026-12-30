// Only the authenticated desktop bridge uses these operations.
use super::{Result, bad, ensure, required, valid_key};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Overview,
    Archive {
        thread: String,
    },
    Finish {
        thread: String,
        phase: String,
    },
    List {
        task: Option<i64>,
        #[serde(default)]
        archived: bool,
        #[serde(default)]
        offset: u32,
    },
    Get {
        thread: String,
        before: Option<i64>,
    },
    Start {
        thread: String,
        previous: Option<String>,
        #[serde(default)]
        partial_history: bool,
        writer: Option<String>,
        agent: String,
        revision: u32,
        task: Option<i64>,
        model: String,
        #[serde(default)]
        options: common::AgentOptions,
        message: String,
    },
    Append {
        thread: String,
        writer: Option<String>,
        role: String,
        speaker: Option<String>,
        message: String,
    },
}
impl Operation {
    pub fn validate(&self) -> Result<()> {
        let valid = match self {
            Self::Overview => true,
            Self::Archive { thread } => valid_key(thread),
            Self::Finish { thread, phase } => {
                valid_key(thread) && matches!(phase.as_str(), "ready" | "question" | "error")
            }
            Self::List { task, .. } => task.is_none_or(|id| id > 0),
            Self::Get { thread, before } => valid_key(thread) && before.is_none_or(|n| n > 0),
            Self::Start {
                thread,
                previous,
                writer,
                agent,
                task,
                model,
                options,
                message,
                ..
            } => {
                valid_key(thread)
                    && previous.as_deref().is_none_or(valid_key)
                    && writer.as_deref().is_none_or(valid_key)
                    && required(agent, 80)
                    && task.is_none_or(|id| id > 0)
                    && options.valid()
                    && required(model, 180)
                    && required(message, 65536)
            }
            Self::Append {
                thread,
                writer,
                role,
                speaker,
                message,
            } => {
                valid_key(thread)
                    && writer
                        .as_deref()
                        .is_none_or(|w| role == "user" && valid_key(w))
                    && speaker.as_ref().is_none_or(|name| required(name, 80))
                    && matches!(role.as_str(), "user" | "assistant" | "event" | "error")
                    && required(message, 2_000_000)
            }
        };
        ensure!(valid, bad("Проверьте параметры чата"));
        Ok(())
    }
}
