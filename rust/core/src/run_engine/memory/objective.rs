use super::{Fault, Item, Kind, Memory, OBJECTIVE, Seed};
use crate::{js_json_utf16::text_size, model::Message, provider_http::policy::js_trim};
use serde_json::Value;

const EMPTY_OBJECTIVE: &str = "[The original request contained non-text input.]";

impl Memory {
    pub(in crate::run_engine) fn capture_objective(&mut self, message: &Message, at: &str) -> Result<(), Fault> {
        if self.config.auto_capture_objective {
            self.capture_once(message, at)?;
        }
        Ok(())
    }

    pub(in crate::run_engine) fn capture_once(&mut self, message: &Message, at: &str) -> Result<Option<&Item>, Fault> {
        if self.rows.values().any(|row| row.kind == Kind::Objective) {
            return Ok(None);
        }
        let content = objective_content(message, self.config.max_item_chars)?;
        self.store(
            Seed {
                id: Some(OBJECTIVE.into()),
                kind: Kind::Objective,
                content,
            },
            at,
            false,
        )
        .map(Some)
    }

    pub(in crate::run_engine) fn rewrite_objective<'a>(
        &mut self,
        originals: impl IntoIterator<Item = &'a Message>,
        rewritten: &Message,
        at: &str,
    ) -> Result<(), Fault> {
        let Some(captured) = self.rows.get(OBJECTIVE) else {
            return Ok(());
        };
        if self.explicit_objective || captured.kind != Kind::Objective {
            return Ok(());
        }
        let limit = self.config.max_item_chars;
        let content = objective_content(rewritten, limit)?;
        if captured.content == content {
            return Ok(());
        }
        for original in originals {
            if captured.content == objective_content(original, limit)? {
                self.store(
                    Seed {
                        id: Some(OBJECTIVE.into()),
                        kind: Kind::Objective,
                        content,
                    },
                    at,
                    false,
                )?;
                break;
            }
        }
        Ok(())
    }
}

fn objective_content(message: &Message, limit: u32) -> Result<String, Fault> {
    const MARKER: &str = "…[objective truncated]";
    let mut content = String::new();
    let mut remaining = usize::try_from(limit).map_err(|_| Fault::InvalidMemory)?;
    for block in message.content.iter().filter(|block| block.kind == "text") {
        let Some(text) = block.fields.get("text").and_then(Value::as_str) else {
            continue;
        };
        if !content.is_empty() && remaining > 0 {
            content.push('\n');
            remaining -= 1;
        }
        let width = text_size(text).0;
        if width <= remaining {
            content.push_str(text);
            remaining -= width;
        } else {
            let head = remaining.saturating_sub(MARKER.encode_utf16().count());
            content.push_str(&crate::js_json_utf16::truncate(text, head));
            content.push_str(&crate::js_json_utf16::truncate(MARKER, remaining - head));
            break;
        }
    }
    let trimmed = js_trim(&content);
    Ok(if trimmed.is_empty() {
        EMPTY_OBJECTIVE.into()
    } else {
        trimmed.to_owned()
    })
}
