use super::{Board, OUTPUT, Result, Tool, allows, parse};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    channel: String,
    thread_id: Option<String>,
    #[serde(default)]
    offset: usize,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    post_id: String,
    #[serde(default)]
    offset: usize,
    limit: Option<usize>,
}
fn bytes(value: &Value) -> Result<usize> {
    serde_json::to_vec(value)
        .map(|b| b.len())
        .map_err(|_| "invalid board result")
}
impl Board {
    pub(super) fn read(&self, who: &str, tool: Tool, raw: &str) -> Result<Value> {
        let value = match tool {
            Tool::BoardChannels => {
                if parse::<Value>(raw)? != json!({}) {
                    return Err("list_channels takes no arguments");
                }
                let channels: Vec<_> = self
                    .channels
                    .iter()
                    .filter(|c| allows(&c.read, who))
                    .map(|c| json!({"channel":c.name,"post":allows(&c.post,who),"reply":allows(&c.reply,who)}))
                    .collect();
                json!({"channels":channels})
            }
            Tool::BoardRead => self.page(who, parse(raw)?)?,
            Tool::BoardList => self.list(who, parse(raw)?)?,
            _ => return Err("invalid board operation"),
        };
        if bytes(&value)? > OUTPUT {
            return Err("board result too large");
        }
        Ok(value)
    }
    fn page(&self, who: &str, request: Read) -> Result<Value> {
        let Read { post_id, offset, limit } = request;
        let (e, w) = self
            .data
            .post(&post_id)
            .filter(|(_, w)| self.channel(who, &w.channel).is_ok())
            .ok_or("post unavailable")?;
        let limit = limit.unwrap_or(20000);
        if !(1..=20000).contains(&limit) || offset > w.text.chars().count() {
            return Err("invalid read range");
        }
        let mut value = json!({"post_id":post_id,"thread_id":w.thread_id.as_ref().unwrap_or(&post_id),
            "channel":w.channel,"author":e.author,"at":e.at,"mentions":w.mentions,"text":"","next_offset":null});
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
        let fields = value.as_object_mut().ok_or("invalid board page")?;
        fields.insert("text".into(), Value::String(text));
        fields.insert("next_offset".into(), json!(next));
        Ok(value)
    }
    fn list(&self, who: &str, request: Page) -> Result<Value> {
        let Page {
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
            let row = json!({"post_id":id,"thread_id":thread_id.as_ref().unwrap_or(&id),"author":e.author,
                "preview":w.text.chars().take(160).collect::<String>()});
            let cost = bytes(&row)? + 1;
            if rows.len() == limit || cost > left {
                next = Some(offset + rows.len());
                break;
            }
            rows.push(row);
            left -= cost;
        }
        Ok(json!({"posts":rows,"next_offset":next}))
    }
}
