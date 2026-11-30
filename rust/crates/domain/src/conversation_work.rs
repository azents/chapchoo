//! Explicit Conversation Work actions, separate from native turn outcomes.

use crate::ConversationText;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkTaskStatus {
    Pending,
    InProgress,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkTask {
    pub text: ConversationText,
    pub status: WorkTaskStatus,
}

#[derive(Debug)]
pub enum SendAction {
    Continue {
        title: Option<ConversationText>,
        tasks: Vec<WorkTask>,
        message: Option<ConversationText>,
    },
    RequestInput {
        message: ConversationText,
    },
    Finish {
        message: ConversationText,
    },
    Ignore,
}

impl SendAction {
    /// Decode the product Send contract without making or observing an effect.
    pub fn from_json(arguments: &[u8]) -> Option<Self> {
        let input: SendInput = serde_json::from_slice(arguments).ok()?;
        let text = |value| ConversationText::parse(value).ok();
        let optional_text = |value| match value {
            Some(value) => text(value).map(Some),
            None => Some(None),
        };
        Some(match input {
            SendInput::Continue {
                title,
                tasks,
                message,
            } => Self::Continue {
                title: optional_text(title)?,
                tasks: tasks
                    .into_iter()
                    .map(|task| {
                        Some(WorkTask {
                            text: text(task.text)?,
                            status: task.status,
                        })
                    })
                    .collect::<Option<_>>()?,
                message: optional_text(message)?,
            },
            SendInput::RequestInput { message } => Self::RequestInput {
                message: text(message)?,
            },
            SendInput::Finish { message } => Self::Finish {
                message: text(message)?,
            },
            SendInput::Ignore {} => Self::Ignore,
        })
    }

    pub fn message(&self) -> Option<&ConversationText> {
        match self {
            Self::Continue { message, .. } => message.as_ref(),
            Self::RequestInput { message } | Self::Finish { message } => Some(message),
            Self::Ignore => None,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskInput {
    text: String,
    status: WorkTaskStatus,
}

#[derive(serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum SendInput {
    Continue {
        #[serde(default, deserialize_with = "supplied_string")]
        title: Option<String>,
        tasks: Vec<TaskInput>,
        #[serde(default, deserialize_with = "supplied_string")]
        message: Option<String>,
    },
    RequestInput {
        message: String,
    },
    Finish {
        message: String,
    },
    Ignore {},
}

fn supplied_string<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    <String as serde::Deserialize>::deserialize(input).map(Some)
}
