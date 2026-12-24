//! Attach nested program tools to their parent tool span.
use super::{Action, Fault, Name, Observation, PendingCapture, Stamp, Wave, fields, json, tool_data};
use crate::run_engine::program::Ending;

impl Wave {
    pub(in crate::run_engine) fn open_program_child(
        &mut self,
        observer: &mut Observation,
        (parent, id, name): (&str, &str, &str),
        stamp: &Stamp,
    ) -> Result<Vec<Action>, Fault> {
        let Some(&owner) = self.tools.get(parent) else {
            return Ok(Vec::new());
        };
        let context = fields(json!({ "toolCallId": id }));
        let (span, action) = observer.open(Name::Tool, (Some(owner), context), stamp)?;
        self.awaiting.push(PendingCapture {
            span,
            data: fields(json!({
                "name": format!("execute_tool {name}"),
                "sdk.tool.parent_call_id": parent,
            })),
        });
        self.tools.insert(id.to_owned(), span);
        Ok(vec![action])
    }

    pub(in crate::run_engine) fn close_program_child(
        &mut self,
        observer: &mut Observation,
        (id, ending): (&str, &Ending),
        stamp: &Stamp,
    ) -> Result<Vec<Action>, Fault> {
        let mut actions = Vec::new();
        if let Some(span) = self.tools.remove(id) {
            observer.close_batch(
                vec![(span, ending.status, tool_data(ending.failure.as_ref()), false)],
                stamp,
                &mut actions,
            )?;
        }
        Ok(actions)
    }
}
