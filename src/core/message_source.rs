//! Where recorded events came from, and what could not be decoded.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt::Write;

/// The recorded message behind one event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MessageSource {
    /// Index into `MissionRecord::topics`
    pub topic: usize,
    /// When the recorder received the message
    pub log_time: DateTime<Utc>,
    /// When the publisher sent it. `None` when the recording does not store it,
    /// as in every rosbag2 SQLite bag.
    pub publish_time: Option<DateTime<Utc>>,
}

/// One topic of a recording and how many of its messages became events.
///
/// The counts describe the whole recording, also after events are filtered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopicSummary {
    pub name: String,
    pub message_type: String,
    pub messages: usize,
    pub decoded: usize,
    pub undecoded: usize,
    /// Why messages were not decoded. For failures, the first error.
    pub undecoded_reason: Option<String>,
}

/// Total number of messages that did not become events.
pub fn undecoded_messages(topics: &[TopicSummary]) -> usize {
    topics.iter().map(|t| t.undecoded).sum()
}

/// One line per topic with undecoded messages, or `None` when there are none.
pub fn undecoded_text(topics: &[TopicSummary]) -> Option<String> {
    let undecoded = undecoded_messages(topics);
    if undecoded == 0 {
        return None;
    }
    let total: usize = topics.iter().map(|t| t.messages).sum();
    let mut text = format!("{undecoded} of {total} messages were not decoded:");
    for topic in topics.iter().filter(|t| t.undecoded > 0) {
        let _ = write!(
            text,
            "\n  {} ({}): {} of {}, {}",
            topic.name,
            topic.message_type,
            topic.undecoded,
            topic.messages,
            topic.undecoded_reason.as_deref().unwrap_or("unknown")
        );
    }
    Some(text)
}
