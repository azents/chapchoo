//! Shared Connector runtime used by the foreground and desktop composition roots.

pub mod completion;
pub mod connector;
pub mod task_scheduling;

#[cfg(test)]
#[path = "../test_support.rs"]
mod test_support;

pub type AppError = Box<dyn std::error::Error + Send + Sync>;
