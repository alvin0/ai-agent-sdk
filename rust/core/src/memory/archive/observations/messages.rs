//! Address each nested text by its message, tool invocation and original child index.
use super::{Candidate, Error, Message, Messages, ObservationHost, Observations, Policy, Projection, ProjectionInput};
use crate::memory::optimizer::{address, candidate_tool};
use crate::{model::ContentBlock, tool_output::spill::SPILL_TOOL_NAME};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

struct Child<'a> {
    message: &'a str,
    call: &'a str,
    block: usize,
    index: usize,
    data: &'a Value,
}

impl Child<'_> {
    fn key(&self) -> String {
        address(self.message, self.call, &self.index.to_string(), ":").concat()
    }

    fn candidate(&self, names: &HashMap<String, String>) -> Option<Candidate> {
        let name = candidate_tool(
            names.get(self.call).map(String::as_str),
            || "",
            |name| *name == SPILL_TOOL_NAME,
        )?;
        if self.data.get("type")?.as_str()? != "text" {
            return None;
        }
        Some(Candidate {
            text: self.data.get("text")?.as_str()?.to_owned(),
            key: self.key(),
            call_id: self.call.to_owned(),
            tool_name: name.to_owned(),
        })
    }

    fn replace(&self, target: &mut Arc<Message>, text: String) -> Option<()> {
        let block = Arc::make_mut(target).content.get_mut(self.block)?;
        let children = block.fields.get_mut("content")?.as_array_mut()?;
        *children.get_mut(self.index)?.get_mut("text")? = Value::String(text);
        Some(())
    }
}

fn result(block: &ContentBlock) -> Option<(&str, &[Value])> {
    if block.kind != "tool-result" {
        return None;
    }
    let id = block.fields.get("toolCallId")?.as_str()?;
    Some((id, block.fields.get("content")?.as_array()?))
}

fn children(message: &Message) -> impl Iterator<Item = Child<'_>> {
    let id = super::super::id(message);
    message
        .content
        .iter()
        .enumerate()
        .filter_map(|(position, block)| Some((position, result(block)?)))
        .flat_map(move |(block, (call, items))| {
            items.iter().enumerate().map(move |(index, data)| Child {
                message: id,
                call,
                block,
                index,
                data,
            })
        })
}

pub(super) fn expose(messages: &[Arc<Message>], records: &mut Observations) {
    for child in messages.iter().flat_map(|m| children(m)) {
        if let Some(row) = records.get_mut(&child.key()) {
            row.exposures = row.exposures.saturating_add(1);
        }
    }
}

pub(super) async fn project(
    projection: &Projection<'_, impl ObservationHost>,
    journal: &ProjectionInput,
    messages: &[Arc<Message>],
    policy: &Policy,
) -> Result<Messages, Error> {
    let mut projected = messages.to_vec();
    for (input, target) in messages.iter().zip(&mut projected) {
        for child in children(input) {
            if projection.work.cancelled() {
                return Ok(messages.to_vec());
            }
            if let Some(item) = child.candidate(&journal.names)
                && let Some(text) = policy.project(projection, &item).await?
            {
                child
                    .replace(target, text)
                    .ok_or_else(|| Error::host("missing observation position"))?;
            }
        }
    }
    Ok(projected)
}
