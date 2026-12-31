//! Message board views. Results are independent of later edits to the journal.
use serde::Serialize;
/// One readable channel.
#[derive(Clone, Debug, Serialize)]
pub struct ChannelAccess {
    /// Channel name.
    pub channel: String,
    /// Whether the caller may open a thread.
    pub post: bool,
    /// Whether the caller may reply.
    pub reply: bool,
}
/// Channels in configuration order.
#[derive(Clone, Debug, Serialize)]
pub struct BoardChannels {
    /// All channels visible to the caller.
    pub channels: Vec<ChannelAccess>,
}
/// A post in the channel or thread index.
#[derive(Clone, Debug, Serialize)]
pub struct PostPreview {
    /// Published id.
    pub post_id: String,
    /// Id of the thread root.
    pub thread_id: String,
    /// Absolute member path.
    pub author: String,
    /// First 160 characters or less.
    pub preview: String,
}
/// Bounded post previews.
#[derive(Clone, Debug, Serialize)]
pub struct PostList {
    /// Results in publication order.
    pub posts: Vec<PostPreview>,
    /// Position to resume, absent at the end.
    pub next_offset: Option<usize>,
}
/// A published message or part of one.
#[derive(Clone, Debug, Serialize)]
pub struct PostPage {
    /// Stable post id.
    pub post_id: String,
    /// Id of the thread root.
    pub thread_id: String,
    /// Channel name.
    pub channel: String,
    /// Absolute member path.
    pub author: String,
    /// Original publication timestamp.
    pub at: String,
    /// Explicit mentions, empty by default.
    pub mentions: Vec<String>,
    /// The requested part of the body.
    pub text: String,
    /// Character offset for the next page, absent at the end.
    pub next_offset: Option<usize>,
}
/// Publication receipt, also returned on an identical retry.
#[derive(Clone, Debug, Serialize)]
pub struct Posted {
    /// Published id.
    pub post_id: String,
    /// Id of the thread root.
    pub thread_id: String,
    /// Target channel.
    pub channel: String,
    /// Absolute member path.
    pub author: String,
}
/// Acknowledgement of notification preferences.
#[derive(Clone, Debug, Serialize)]
pub struct SubscriptionState {
    /// Target channel.
    pub channel: String,
    /// Thread for replies, absent for channel roots.
    pub thread_id: Option<String>,
    /// Whether notifications are enabled.
    pub subscribed: bool,
}
/// Result of one successful message board operation.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum BoardAnswer {
    /// Readable channels.
    Channels(BoardChannels),
    /// Published posts.
    List(PostList),
    /// One page of text.
    Read(PostPage),
    /// New or replayed post.
    Posted(Posted),
    /// Saved preference.
    Subscribed(SubscriptionState),
}
