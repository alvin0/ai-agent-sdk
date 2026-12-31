//! Typed channel commands. The log, permissions and paging limits live on the board.
use super::{Binding, Config, Result, Tool, parse};
use serde::{Deserialize, Serialize};

/// A team message board. Supply one to 32 distinct channels. Storage is local by default.
#[derive(Clone, Debug)]
pub struct ManagedMessageBoardOptions {
    /// Channels in the order used by list_channels.
    pub channels: Vec<Channel>,
}
impl ManagedMessageBoardOptions {
    /// Use the supplied channel rules. They are validated when the team opens.
    pub fn new(channels: impl IntoIterator<Item = Channel>) -> Self {
        Self {
            channels: channels.into_iter().collect(),
        }
    }
}
impl Config {
    pub(crate) fn resident(
        options: Option<ManagedMessageBoardOptions>,
        store: Option<crate::team::memory::TeamStoreOptions>,
    ) -> Option<Self> {
        if options.is_none() && store.is_none() {
            return None;
        }
        Some(Self {
            channels: options.map(|o| o.channels).unwrap_or_default(),
            binding: store.map(Binding::from),
        })
    }
}

/// Channel permissions use absolute paths such as /root or /root/reviewer.
/// Omission permits everyone with read access. An empty list permits nobody.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    /// A team name of up to 64 bytes.
    pub name: String,
    #[serde(default, deserialize_with = "super::acl")]
    pub(super) read: Option<Vec<String>>,
    #[serde(default, deserialize_with = "super::acl")]
    pub(super) post: Option<Vec<String>>,
    #[serde(default, deserialize_with = "super::acl")]
    pub(super) reply: Option<Vec<String>>,
}
fn paths(items: impl IntoIterator<Item = impl Into<String>>) -> Vec<String> {
    items.into_iter().map(Into::into).collect()
}
impl Channel {
    /// Allow every member to read, post and reply.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            read: None,
            post: None,
            reply: None,
        }
    }
    /// Restrict all operations to readers on this list.
    pub fn read(mut self, members: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.read = Some(paths(members));
        self
    }
    /// Restrict new threads to these readers.
    pub fn post(mut self, members: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.post = Some(paths(members));
        self
    }
    /// Restrict replies to these readers.
    pub fn reply(mut self, members: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.reply = Some(paths(members));
        self
    }
}

/// A message and a stable request id for this author. Repeating the identical request is idempotent.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Write {
    /// Target channel.
    pub channel: String,
    /// Required request id, up to 128 bytes.
    pub request_id: String,
    /// Existing thread. Starts a new one by default.
    pub thread_id: Option<String>,
    /// Nonblank text, up to 65,536 bytes.
    pub text: String,
    /// Up to eight member paths to notify. Empty by default.
    #[serde(default)]
    pub mentions: Vec<String>,
}
impl Write {
    /// Start a thread without mentions.
    pub fn new(channel: impl Into<String>, request_id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            channel: channel.into(),
            request_id: request_id.into(),
            text: text.into(),
            thread_id: None,
            mentions: vec![],
        }
    }
    /// Reply in an existing thread.
    pub fn thread(mut self, id: impl Into<String>) -> Self {
        self.thread_id = Some(id.into());
        self
    }
    /// Request a quiet preview for these readers. Explicit opt-outs take precedence.
    pub fn mentions(mut self, members: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.mentions = paths(members);
        self
    }
}

/// A durable opt-in or opt-out, scoped to the channel by default.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Subscription {
    /// Target channel.
    pub channel: String,
    /// Required idempotency key.
    pub request_id: String,
    /// Restrict the subscription to replies to this thread.
    pub thread_id: Option<String>,
    /// False suppresses even explicit mentions.
    pub subscribed: bool,
}
impl Subscription {
    /// Subscribe to or opt out of top-level posts.
    pub fn new(channel: impl Into<String>, request_id: impl Into<String>, subscribed: bool) -> Self {
        Self {
            channel: channel.into(),
            request_id: request_id.into(),
            thread_id: None,
            subscribed,
        }
    }
    /// Subscribe to or opt out of replies on one existing thread.
    pub fn thread(mut self, id: impl Into<String>) -> Self {
        self.thread_id = Some(id.into());
        self
    }
}

/// Page of posts or replies. Defaults to the first ten threads.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListPosts {
    /// Target channel.
    pub channel: String,
    /// Existing thread id for replies. By default only roots are listed.
    pub thread_id: Option<String>,
    /// Zero-based position among matching posts, initially zero.
    #[serde(default)]
    pub offset: usize,
    /// From one to 50, default ten.
    pub limit: Option<usize>,
}
impl ListPosts {
    /// List new threads on a channel, in publication order.
    pub fn new(channel: impl Into<String>) -> Self {
        Self {
            channel: channel.into(),
            thread_id: None,
            offset: 0,
            limit: None,
        }
    }
    /// Limit the response to replies in a thread.
    pub fn thread(mut self, id: impl Into<String>) -> Self {
        self.thread_id = Some(id.into());
        self
    }
    /// Begin at this position.
    pub fn offset(mut self, offset: usize) -> Self {
        self.offset = offset;
        self
    }
    /// Return at most this many matching posts.
    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }
}
/// Portion of one post. Offsets count Unicode scalar values.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadPost {
    /// Published post id.
    pub post_id: String,
    /// First character, initially zero.
    #[serde(default)]
    pub offset: usize,
    /// From one to 20,000, default 20,000 subject to the output byte budget.
    pub limit: Option<usize>,
}
impl ReadPost {
    /// Begin at the start of the post.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            post_id: id.into(),
            offset: 0,
            limit: None,
        }
    }
    /// Resume at the given character offset.
    pub fn offset(mut self, offset: usize) -> Self {
        self.offset = offset;
        self
    }
    /// Request at most this many characters.
    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }
}
/// Operations available to a board member.
pub enum BoardQuery {
    /// Discover readable channels.
    Channels,
    /// Retrieve post previews.
    List(ListPosts),
    /// Read one page.
    Read(ReadPost),
    /// Publish with quiet notices.
    Post(Write),
    /// Publish silently.
    Append(Write),
    /// Change notification preferences.
    Subscribe(Subscription),
}
impl BoardQuery {
    pub(crate) fn tool(tool: Tool, raw: &str) -> Result<Self> {
        match tool {
            Tool::BoardChannels if parse::<serde_json::Value>(raw)? == serde_json::json!({}) => Ok(Self::Channels),
            Tool::BoardChannels => Err("list_channels takes no arguments"),
            Tool::BoardRead => parse(raw).map(Self::Read),
            Tool::BoardList => parse(raw).map(Self::List),
            Tool::BoardPost => parse(raw).map(Self::Post),
            Tool::BoardAppend => parse(raw).map(Self::Append),
            Tool::BoardSubscribe => parse(raw).map(Self::Subscribe),
            _ => Err("invalid board operation"),
        }
    }
}
