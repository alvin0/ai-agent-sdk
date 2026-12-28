//! Observe the hooks of a run: those that the host calls, and those that ended already.
use super::{
    Action, Fault, Hook, Map, Name, Observation, Operation, PendingCapture, SpanHandle, Stamp, Transition, Wave, fields,
};
use crate::run_engine::{
    Completion,
    lifecycle_hooks::handled::Heard,
    observation::record::{Ended, Note, Record, Started},
};
use serde_json::json;

pub(super) enum Told {
    Open(Vec<Record>),
    Start(Started),
    End(Started),
}

impl Wave {
    pub(in crate::run_engine) fn settled_hook(&self, replies: &[Completion]) -> Option<Ended> {
        let (operation, _) = self.hook.as_ref()?;
        replies.iter().find_map(|reply| operation.settled(reply))
    }

    /// The host called the hook. Hooks of the application may still run inside it.
    pub(in crate::run_engine) fn finish_hook(&mut self, ended: Ended) {
        self.ending = Some(ended);
    }

    /// Tell what ran inside the hook that the host called, and end it when nothing runs there.
    /// Returns what is left to tell.
    pub(super) fn enqueue_inner_hooks(&mut self, heard: Heard) -> Vec<Note> {
        let Heard {
            notes, running, broken, ..
        } = heard;
        let Some(ended) = self.ending.take() else {
            return notes;
        };
        let mut notes = notes.into_iter().peekable();
        while let Some(note) = notes.next_if(|note| matches!(note, Note::Ran(_))) {
            self.enqueue_note(note);
        }
        let ended = broken.unwrap_or(ended);
        if running && notes.peek().is_none() {
            self.ending = Some(ended);
        } else {
            self.close_hook(ended);
        }
        notes.collect()
    }

    pub(super) fn enqueue_notes(&mut self, notes: Vec<Note>) {
        for note in notes {
            self.enqueue_note(note);
        }
    }

    fn enqueue_note(&mut self, note: Note) {
        match note {
            Note::Enter(hook) => {
                let holds_tools = hook.holds_completed_tools();
                self.next.push_back(Transition::EnterHook(hook));
                if holds_tools {
                    self.enqueue_completed_tools();
                }
            }
            Note::Ran(records) => self.next.push_back(Transition::Records(Told::Open(records))),
            Note::Leave(ended) => self.next.push_back(Transition::LeaveHook(ended)),
        }
    }

    pub(super) fn close_hook(&mut self, ended: Ended) {
        let Some((operation, span)) = self.hook.take() else {
            return;
        };
        self.next.push_back(match span {
            Some(span) => Transition::CloseHook(span, ended),
            None => Transition::Records(Told::Open(vec![Record {
                ended,
                ..Record::implied(operation.kind)
            }])),
        });
    }

    pub(super) fn tell_records(
        &mut self,
        told: Told,
        (observer, root): (&mut Observation, SpanHandle),
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        let next = match told {
            Told::Open(records) => Told::Start(observer.open_records((root, records), (stamp, actions))?),
            Told::Start(started) => {
                actions.extend(observer.start_records(&started, stamp)?);
                Told::End(started)
            }
            Told::End(started) => return observer.end_records(started, (stamp, actions)),
        };
        self.next.push_front(Transition::Records(next));
        Ok(())
    }

    pub(super) fn open_hook(
        &mut self,
        observer: &mut Observation,
        (root, hook): (SpanHandle, &Hook),
        stamp: &Stamp,
    ) -> Result<(SpanHandle, Action), Fault> {
        let (span, action) = observer.open(Name::Hook, (Some(root), Map::new()), stamp)?;
        self.awaiting.push(PendingCapture {
            span,
            data: fields(json!({ "name": hook.name() })),
        });
        Ok((span, action))
    }

    pub(super) fn start_hook(
        &mut self,
        operation: Operation,
        (observer, root): (&mut Observation, SpanHandle),
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        let (span, action) = self.open_hook(observer, (root, &operation.kind), stamp)?;
        self.hook = Some((operation, Some(span)));
        actions.push(action);
        Ok(())
    }
}
