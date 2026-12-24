//! A session may borrow a public history for one synchronous carrier call.
use super::JsonSession;
use crate::run_engine::{
    Fault, RunEvents,
    history_log::{
        HistoryLog, Images, LimitsInput, Restored,
        captured::Journal,
        cursor::{Cursor, Transcript},
    },
    image_text,
    wire::{WireFault, decode},
};
use serde::Deserialize;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct JsonHistory(Arc<Mutex<Journal>>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Start {
    #[serde(default)]
    limits: LimitsInput,
    images: Option<Images>,
    restored: Option<Restored>,
}

pub(super) struct Checkpoint {
    identity: Arc<Mutex<Journal>>,
    cursor: Option<Cursor>,
}

impl JsonHistory {
    pub fn new(encoded: &str) -> Result<Self, WireFault> {
        if encoded.starts_with('[') {
            return Self::capture_first(encoded)?.ok_or(WireFault::Run(Fault::InvalidHistorySnapshot));
        }
        let log = {
            let Start {
                limits,
                images,
                restored,
            } = decode(encoded)?;
            let mut log = Journal::new(limits).map_err(WireFault::Run)?;
            log.log.configure_images(images)?;
            if let Some(snapshot) = restored {
                log.log.restore_entries(snapshot)?;
            }
            log
        };
        Ok(Self(Arc::new(Mutex::new(log))))
    }

    /// No handle means the general validator must admit this candidate.
    /// Transport, configuration and journal faults are never fallback signals.
    pub fn capture_first(encoded: &str) -> Result<Option<Self>, WireFault> {
        let (limits, facts, arrays, row): (LimitsInput, u32, u32, &serde_json::value::RawValue) =
            serde_json::from_str(encoded).map_err(WireFault::Input)?;
        let mut log = Journal::new(limits).map_err(WireFault::Run)?;
        if log.capture(row.get(), facts, arrays).is_none() {
            return Ok(None);
        }
        Ok(Some(Self(Arc::new(Mutex::new(log)))))
    }

    /// An accepted write reserves the next candidate ordinal and reports
    /// the cumulative UTF-8 charge. An unsupported candidate consumes neither.
    pub fn capture_receipt(&self, input: &str, facts: u32, arrays: u32) -> Result<String, WireFault> {
        let mut journal = self.journal()?;
        Ok(match journal.capture(input, facts, arrays) {
            Some(bytes) => format!("[{},{bytes}]", journal.next_sequence()),
            None => "null".to_owned(),
        })
    }

    pub fn snapshot(&self) -> Result<String, WireFault> {
        self.journal()?.snapshot()
    }

    pub fn view(&self, input: &str) -> Result<String, WireFault> {
        super::history_view::view(&mut *self.journal()?, input)
    }

    /// Accept a detached host row with no lossy JSON fields. Zero requests
    /// general admission of the same candidate, without consuming a sequence.
    pub fn capture_entry(&self, input: &str, facts: u32, arrays: u32) -> Result<f64, WireFault> {
        let mut journal = self.journal()?;
        Ok(journal.capture(input, facts, arrays).unwrap_or_default() as f64)
    }

    pub fn append(&self, input: &str) -> Result<String, WireFault> {
        super::history_view::append_detached(&mut self.lock()?.log, input)
    }

    pub fn generation(&self) -> Result<u32, WireFault> {
        // Compact admission excludes replacements, so it cannot advance generation.
        Ok(self.journal()?.log.generation())
    }

    fn journal(&self) -> Result<std::sync::MutexGuard<'_, Journal>, WireFault> {
        image_text::idle()?;
        self.0.lock().map_err(|_| WireFault::Run(Fault::HostFailure))
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Journal>, WireFault> {
        let mut journal = self.journal()?;
        journal.promote()?;
        Ok(journal)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TurnAdmission {
    config: super::SessionConfig,
    command: super::Start,
    response_bytes: Option<f64>,
    #[serde(default)]
    terminal_only: bool,
}

impl JsonSession {
    /// Acquire the journal only after decoding the complete admission. The
    /// inline delivery queue never escapes the lifetime of the direct turn.
    pub fn open_turn(history: &JsonHistory, packet: &str) -> Result<(Self, String), WireFault> {
        let TurnAdmission {
            config,
            command,
            response_bytes,
            terminal_only,
        } = decode(packet)?;
        let mut session = Self::from_config(config)?;
        session.terminal_only = Some(terminal_only);
        let bytes = (4.0 * response_bytes.unwrap_or(33_554_432.0)).clamp(16_777_216.0, 9_007_199_254_740_991.0);
        let events = RunEvents::new(100_000.0, bytes).map_err(WireFault::Run)?;
        let output = session.begin_turn(history, command, events)?;
        Ok((session, output))
    }

    pub fn start_turn(
        &mut self,
        history: &mut JsonHistory,
        packet: &str,
        events: &RunEvents,
    ) -> Result<String, WireFault> {
        self.begin_turn(history, decode(packet)?, events.clone())
    }

    fn begin_turn(
        &mut self,
        history: &JsonHistory,
        mut input: super::Start,
        events: RunEvents,
    ) -> Result<String, WireFault> {
        use crate::run_engine::session_stream::Surface;
        if input.trace_details.surface != Surface::AgentInline {
            input.trace_details.surface = Surface::Turn;
        }
        self.with_history(Some(history), |session| {
            session.start_run(input, Some(events), |packet| packet.encode())
        })
    }

    pub fn resume_with_history(&mut self, history: &mut JsonHistory, packet: &str) -> Result<String, WireFault> {
        self.with_history(Some(history), |session| session.resume(packet))
    }

    pub fn abort_with_history(&mut self, history: &mut JsonHistory, packet: &str) -> Result<String, WireFault> {
        self.with_history(Some(history), |session| session.abort(packet))
    }

    /// Borrow a shared journal only for the duration of one synchronous carrier call.
    pub fn with_history<T>(
        &mut self,
        history: Option<&JsonHistory>,
        operation: impl FnOnce(&mut Self) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let Some(history) = history else {
            return operation(self);
        };
        let mut log = history.lock()?;
        let guard = self.borrow_history(&history.0, &mut log.log, false)?;
        operation(guard.session)
    }

    /// Manual compaction selects directly from the journal. On first attach
    /// do not clone the prefix into the model transcript just to discard it.
    /// An ordinary operation will reconcile from the surviving surface.
    pub fn with_compaction_history<T>(
        &mut self,
        history: Option<&JsonHistory>,
        operation: impl FnOnce(&mut Self) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let Some(history) = history else { return operation(self) };
        let mut log = history.lock()?;
        let defer = self.active.is_none();
        let guard = self.borrow_history(&history.0, &mut log.log, defer)?;
        operation(guard.session)
    }

    fn borrow_history<'a>(
        &'a mut self,
        identity: &Arc<Mutex<Journal>>,
        log: &'a mut Box<HistoryLog>,
        defer: bool,
    ) -> Result<Borrow<'a>, WireFault> {
        let checkpoint = self
            .shared_history
            .as_ref()
            .filter(|known| Arc::ptr_eq(&known.identity, identity));
        if checkpoint.is_none() && self.active.is_some() {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        // On ordinary receipts the same journal comes back unchanged. Its
        // cursor is already up to date after the preceding guard was dropped.
        match checkpoint.and_then(|known| known.cursor) {
            Some(cursor) if cursor != log.cursor() => {
                let (_, delta) = log.changes(cursor);
                self.reconcile_history(delta)?;
            }
            Some(_) => {}
            None => {
                if checkpoint.is_none() {
                    self.capture_shared_objective(log)?;
                }
                if !defer {
                    self.reconcile_history(Transcript::Replaced {
                        messages: log.messages().collect(),
                        task_changed: false,
                    })?;
                }
                self.shared_history = Some(Checkpoint {
                    identity: Arc::clone(identity),
                    cursor: (!defer).then(|| log.cursor()),
                });
            }
        }
        std::mem::swap(&mut self.log, log);
        Ok(Borrow { session: self, log })
    }

    fn capture_shared_objective(&mut self, log: &HistoryLog) -> Result<(), WireFault> {
        if self.memory_policy.is_some_and(|policy| policy.auto_capture_objective)
            && let Some(memory) = &mut self.memory
            && let Some(first) = log.messages().find(|item| super::super::history_log::human_input(item))
        {
            let at = self
                .config
                .initialized_at
                .as_deref()
                .ok_or(Fault::InvalidMemory)
                .map_err(WireFault::Run)?;
            memory.write(|memory| memory.capture_once(first, at).map(|_| ()).map_err(WireFault::Run))?;
        }
        Ok(())
    }

    fn reconcile_history(&mut self, delta: Transcript<'_>) -> Result<(), WireFault> {
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.committed_messages > active.run.history.len())
        {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        match (&mut self.active, delta) {
            (_, Transcript::Current) => {}
            (None, Transcript::Appended(messages)) => {
                self.history_needs_pairing |= crate::run_engine::history_pairing::has_call(messages.iter().copied());
                self.history.extend(messages.into_iter().cloned());
            }
            (None, Transcript::Replaced { messages, .. }) => {
                self.history_needs_pairing = crate::run_engine::history_pairing::has_call(messages.iter().copied());
                self.history = messages.into_iter().cloned().collect();
            }
            (Some(active), Transcript::Appended(messages)) => {
                active
                    .run
                    .reconcile_objective(messages.iter().copied())
                    .map_err(WireFault::Run)?;
                active.run.history_needs_pairing |=
                    crate::run_engine::history_pairing::has_call(messages.iter().copied());
                let position = active.committed_messages;
                active.committed_messages = position
                    .checked_add(messages.len())
                    .ok_or(WireFault::Run(Fault::IdExhausted))?;
                drop(
                    active
                        .run
                        .history
                        .splice(position..position, messages.into_iter().cloned()),
                );
            }
            (Some(active), Transcript::Replaced { messages, task_changed }) => {
                if task_changed {
                    active.run.note_pending_objective().map_err(WireFault::Run)?;
                }
                active.run.history_needs_pairing |=
                    crate::run_engine::history_pairing::has_call(messages.iter().copied());
                let previous = std::mem::replace(&mut active.committed_messages, messages.len());
                drop(active.run.history.splice(..previous, messages.into_iter().cloned()));
                active.run.refresh_context_history();
            }
        }
        Ok(())
    }
}

struct Borrow<'a> {
    session: &'a mut JsonSession,
    log: &'a mut Box<HistoryLog>,
}

impl Drop for Borrow<'_> {
    fn drop(&mut self) {
        if let Some(checkpoint) = &mut self.session.shared_history {
            checkpoint.cursor = checkpoint.cursor.map(|_| self.session.log.cursor());
        }
        std::mem::swap(&mut self.session.log, self.log);
    }
}

#[cfg(test)]
mod tests;
