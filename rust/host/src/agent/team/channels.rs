//! Application calls and model calls share the team journal and the mailbox.
use super::{
    BoardChannels, BoardPost, BoardSubscription, Error, ListPosts, PostList, PostPage, Posted, ReadPost,
    SubscriptionState, Team, TeamBuilder, TeamStoreOptions,
    resident::{BoardAnswer, BoardQuery, TeamStoreCommand, TeamStoreStep},
};
use crate::MemoryStore;
use std::sync::Arc;

/// A view of the team's message channels. The actor is a local member name.
pub struct MessageBoard<'a>(&'a Team);

impl TeamBuilder {
    /// Persist channel and subscription changes. Requires configured channels.
    /// Without this binding the board is local. Set a stable team id to reopen the board.
    pub fn message_board_store(mut self, options: TeamStoreOptions, store: impl MemoryStore + 'static) -> Self {
        self.board = Some((options, Arc::new(store)));
        self
    }
}
impl Team {
    /// Access message channels. Operations fail if no channels were configured.
    pub fn message_board(&self) -> MessageBoard<'_> {
        MessageBoard(self)
    }
}

impl MessageBoard<'_> {
    async fn execute(&self, actor: &str, query: BoardQuery) -> Result<BoardAnswer, Error> {
        let team = self.0;
        team.open_stores(None).await?;
        let mut driver = team.inner.lock().await;
        driver.check()?;
        let action = TeamStoreCommand::channel(actor, query, driver.now());
        if let Some(queue) = &team.stores {
            drop(driver);
            return queue.submit(&Arc::downgrade(&team.inner), action).await?.answer();
        }
        match driver.core.store_step(action)? {
            TeamStoreStep::Done(reply) => reply.answer(),
            TeamStoreStep::Call(..) => Err(Error::host("missing board store")),
        }
    }
    /// All channels this member can read and the applicable posting rights.
    pub async fn list_channels(&self, actor: &str) -> Result<BoardChannels, Error> {
        match self.execute(actor, BoardQuery::Channels).await? {
            BoardAnswer::Channels(list) => Ok(list),
            _ => Err(Error::host("missing channel list")),
        }
    }
    /// List matching post previews in publication order. Defaults to ten results.
    pub async fn list_posts(&self, actor: &str, page: ListPosts) -> Result<PostList, Error> {
        match self.execute(actor, BoardQuery::List(page)).await? {
            BoardAnswer::List(list) => Ok(list),
            _ => Err(Error::host("missing post list")),
        }
    }
    /// Fetch a bounded page of a post, starting at the beginning by default.
    pub async fn read_post(&self, actor: &str, page: ReadPost) -> Result<PostPage, Error> {
        match self.execute(actor, BoardQuery::Read(page)).await? {
            BoardAnswer::Read(text) => Ok(text),
            _ => Err(Error::host("missing post page")),
        }
    }
    /// Publish a post, sending quiet previews to eligible subscribers and mentions.
    pub async fn post(&self, actor: &str, body: BoardPost) -> Result<Posted, Error> {
        self.publish(actor, BoardQuery::Post(body)).await
    }
    /// Publish a post without notifications.
    pub async fn append(&self, actor: &str, body: BoardPost) -> Result<Posted, Error> {
        self.publish(actor, BoardQuery::Append(body)).await
    }
    async fn publish(&self, actor: &str, query: BoardQuery) -> Result<Posted, Error> {
        match self.execute(actor, query).await? {
            BoardAnswer::Posted(post) => Ok(post),
            _ => Err(Error::host("missing publication receipt")),
        }
    }
    /// Opt into or out of channel or thread previews. A post subscribes its author to replies by default.
    pub async fn subscribe(&self, actor: &str, change: BoardSubscription) -> Result<SubscriptionState, Error> {
        match self.execute(actor, BoardQuery::Subscribe(change)).await? {
            BoardAnswer::Subscribed(status) => Ok(status),
            _ => Err(Error::host("missing subscription receipt")),
        }
    }
}
