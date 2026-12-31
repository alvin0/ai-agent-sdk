use super::{
    Board, BoardAnswer, BoardChannels, BoardQuery, ChannelAccess, ListPosts, OUTPUT, PostList, PostPage, PostPreview,
    ReadPost, Result, allows,
};
fn bytes(value: &impl serde::Serialize) -> Result<usize> {
    serde_json::to_vec(value)
        .map(|b| b.len())
        .map_err(|_| "invalid board result")
}
impl Board {
    pub(super) fn read(&self, who: &str, query: BoardQuery) -> Result<BoardAnswer> {
        let value = match query {
            BoardQuery::Channels => {
                let channels: Vec<_> = self
                    .channels
                    .iter()
                    .filter(|c| allows(&c.read, who))
                    .map(|c| ChannelAccess {
                        channel: c.name.clone(),
                        post: allows(&c.post, who),
                        reply: allows(&c.reply, who),
                    })
                    .collect();
                BoardAnswer::Channels(BoardChannels { channels })
            }
            BoardQuery::Read(page) => BoardAnswer::Read(self.page(who, page)?),
            BoardQuery::List(page) => BoardAnswer::List(self.list(who, page)?),
            _ => return Err("invalid board operation"),
        };
        if bytes(&value)? > OUTPUT {
            return Err("board result too large");
        }
        Ok(value)
    }
    fn page(&self, who: &str, request: ReadPost) -> Result<PostPage> {
        let ReadPost { post_id, offset, limit } = request;
        let (e, w) = self
            .data
            .post(&post_id)
            .filter(|(_, w)| self.channel(who, &w.channel).is_ok())
            .ok_or("post unavailable")?;
        let limit = limit.unwrap_or(20000);
        if !(1..=20000).contains(&limit) || offset > w.text.chars().count() {
            return Err("invalid read range");
        }
        let mut value = PostPage {
            thread_id: w.thread_id.as_ref().unwrap_or(&post_id).clone(),
            post_id,
            channel: w.channel.clone(),
            author: e.author.clone(),
            at: e.at.clone(),
            mentions: w.mentions.clone(),
            text: String::new(),
            next_offset: None,
        };
        let mut left = OUTPUT.saturating_sub(bytes(&value)? + 20);
        let mut text = String::new();
        let mut next = None;
        for (n, c) in w.text.chars().skip(offset).enumerate() {
            let cost = match c {
                '"' | '\\' => 2,
                c if c.is_control() => 6,
                _ => c.len_utf8(),
            };
            if n == limit || cost > left {
                next = Some(offset + n);
                break;
            }
            left -= cost;
            text.push(c);
        }
        value.text = text;
        value.next_offset = next;
        Ok(value)
    }
    fn list(&self, who: &str, request: ListPosts) -> Result<PostList> {
        let ListPosts {
            channel,
            thread_id,
            offset,
            limit,
        } = request;
        self.channel(who, &channel)?;
        self.data.thread(&channel, thread_id.as_deref())?;
        let limit = limit.unwrap_or(10);
        if !(1..=50).contains(&limit) {
            return Err("invalid page size");
        }
        let mut rows = Vec::new();
        let mut next = None;
        let mut left = OUTPUT - 128;
        let matches = self.data.posts.iter().enumerate().filter_map(|(i, index)| {
            let e = self.data.entries.get(*index)?;
            match &e.action {
                super::Action::Post(w) | super::Action::Append(w)
                    if w.channel == channel && w.thread_id == thread_id =>
                {
                    Some((i, e, w))
                }
                _ => None,
            }
        });
        for (i, e, w) in matches.skip(offset) {
            let id = format!("p{}", i + 1);
            let row = PostPreview {
                thread_id: thread_id.as_ref().unwrap_or(&id).clone(),
                post_id: id,
                author: e.author.clone(),
                preview: w.text.chars().take(160).collect(),
            };
            let cost = bytes(&row)? + 1;
            if rows.len() == limit || cost > left {
                next = Some(offset + rows.len());
                break;
            }
            rows.push(row);
            left -= cost;
        }
        Ok(PostList {
            posts: rows,
            next_offset: next,
        })
    }
}
