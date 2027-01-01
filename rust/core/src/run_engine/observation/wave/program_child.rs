//! The tools that a program calls are tools of the run, as the calls of the model are.
use super::{Action, Fault, Name, Observation, PendingCapture, Stamp, Wave, fields, json, tool_data};
use crate::run_engine::session_stream::ProgramTrace;

impl Wave {
    pub(in crate::run_engine) fn open_program_child(
        &mut self,
        observer: &mut Observation,
        (_, id, name): (&str, &str, &str),
        stamp: &Stamp,
    ) -> Result<Vec<Action>, Fault> {
        let Some(root) = self.root else {
            return Ok(Vec::new());
        };
        let context = fields(json!({ "toolCallId": id }));
        let (span, action) = observer.open(Name::Tool, (Some(root), context), stamp)?;
        self.awaiting.push(PendingCapture {
            span,
            data: fields(json!({ "name": format!("execute_tool {name}") })),
        });
        self.tools.insert(id.to_owned(), span);
        Ok(vec![action])
    }

    /// One reply can end a child together with its wait for an approval.
    pub(in crate::run_engine) fn close_program_spans(
        &mut self,
        observer: &mut Observation,
        changes: &[ProgramTrace<'_>],
        stamp: &Stamp,
    ) -> Result<Vec<Action>, Fault> {
        let ends = changes.iter().filter_map(|change| match *change {
            ProgramTrace::Answered(ended) => {
                let span = self.program_wait.take()?;
                Some((span, ended.ended.status, ended.ended.clone().data(), false))
            }
            ProgramTrace::Close((id, ending)) => {
                let span = self.tools.remove(id)?;
                Some((span, ending.status, tool_data(ending.failure.as_ref()), false))
            }
            ProgramTrace::Open(..) | ProgramTrace::Asked(_) | ProgramTrace::Hook(_) => None,
        });
        let ends: Vec<_> = ends.collect();
        let mut actions = Vec::new();
        if !ends.is_empty() {
            observer.close_batch(ends, stamp, &mut actions)?;
        }
        Ok(actions)
    }
}
