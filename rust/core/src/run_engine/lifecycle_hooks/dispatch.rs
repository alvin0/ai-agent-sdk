//! Capture one registration table and issue bounded waves by event subject.
use super::{Event, HookId, Receipt, Record, Registration, Resolution};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub(in crate::run_engine) enum Matcher {
    #[default]
    Any,
    Names(Vec<String>),
    HostRegex,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(in crate::run_engine) enum Hook {
    /// The host sends callback slots in capture order. Regex objects stay live
    /// on the host and never participate in JSON serialization.
    Host(
        Event,
        Option<super::OnFailure>,
        serde_json::Value,
        serde_json::Value,
        Option<u32>,
        Option<String>,
    ),
    Capture(Event, Option<super::OnFailure>, bool, Option<String>, bool, Option<u32>),
    /// Explicit IDs are accepted from the typed Cargo protocol and checked
    /// against the same ordinal as a live host capture.
    Registered {
        registration: Registration,
        #[serde(rename = "timeoutMs")]
        timeout_ms: Option<u32>,
        #[serde(default)]
        matcher: Matcher,
    },
}

impl Hook {
    fn admit(self, index: usize) -> Result<(Registration, Matcher, u32), Fault> {
        let id = HookId(u32::try_from(index).map_err(|_| Fault::InvalidRegistration)?);
        let (row, matcher, timeout) = match self {
            Self::Host(event, on_failure, asynchronous, matcher, timeout, label) => {
                let regex = !matcher.is_null() && !matcher.is_string();
                let hook = Self::Capture(
                    event,
                    on_failure,
                    asynchronous == true,
                    matcher.as_str().map(str::to_owned),
                    regex,
                    timeout,
                );
                let (row, matcher, timeout) = hook.admit(index)?;
                return Ok((Registration { label, ..row }, matcher, timeout));
            }
            Self::Capture(event, on_failure, background, pattern, regex, timeout) => {
                let matcher = match (pattern.as_deref(), regex) {
                    (None, true) => Matcher::HostRegex,
                    (Some(_), true) => return Err(Fault::InvalidRegistration),
                    (None | Some("*"), false) => Matcher::Any,
                    (Some(text), false) => Matcher::Names(text.split('|').map(str::to_owned).collect()),
                };
                let on_failure = on_failure.unwrap_or(super::OnFailure::Ignore);
                (
                    Registration {
                        id,
                        event,
                        background,
                        on_failure,
                        label: None,
                    },
                    matcher,
                    timeout,
                )
            }
            Self::Registered {
                registration,
                matcher,
                timeout_ms,
            } => (registration, matcher, timeout_ms),
        };
        let timeout = timeout.unwrap_or(super::event::DEFAULT_HOOK_TIMEOUT_MS);
        if row.id != id || !(1..=2_147_483_647).contains(&timeout) {
            return Err(Fault::InvalidRegistration);
        }
        Ok((row, matcher, timeout))
    }
}

#[derive(Default)]
pub(in crate::run_engine) struct Registry {
    pub(super) child_deliveries: std::sync::Mutex<Vec<super::admission::Delivery>>,
    pub(super) catalog: std::sync::OnceLock<()>,
    member: std::sync::OnceLock<Member>,
    registrations: Vec<Registration>,
    pending: std::sync::Arc<std::sync::Mutex<BTreeMap<HookId, u32>>>,
    entries: BTreeMap<Event, Vec<Entry>>,
}

struct Entry {
    id: HookId,
    timeout_ms: u32,
    matcher: Matcher,
    background: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub(in crate::run_engine) enum Fault {
    InvalidRegistration,
    UnknownReceipt,
    InvalidReceipt,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Wave {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) member: Option<Member>,
    pub(super) event: Event,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) subject: Option<String>,
    pub(super) handlers: Vec<Handler>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Handler {
    pub(super) id: HookId,
    pub(super) timeout_ms: u32,
    pub(super) background: bool,
    pub(super) match_regex: bool,
    fields: Vec<&'static str>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reply {
    #[serde(default)]
    pub(super) unmatched: Vec<HookId>,
    #[serde(default)]
    pub(super) receipts: Vec<Receipt>,
    #[serde(default)]
    pub(super) background: Vec<HookId>,
    #[serde(default)]
    copy_failed: bool,
}

impl Reply {
    pub(super) fn foreground(receipts: Vec<Receipt>) -> Self {
        Self {
            receipts,
            background: Vec::new(),
            unmatched: Vec::new(),
            copy_failed: false,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Member {
    pub(super) agent_id: String,
    pub(super) agent_type: String,
}

impl Wave {
    /// The first hooks of a call. They also run behind a hook that stopped the run.
    pub(in crate::run_engine) fn opens_call(&self) -> bool {
        self.event == Event::PreToolUse
    }

    pub(in crate::run_engine) fn permission_hook(&self) -> bool {
        // Within ToolPolicy, Notification is the broker's approval-pending wave.
        // Start it before handing the preceding permission message to a reader.
        matches!(
            self.event,
            Event::PermissionRequest | Event::PermissionDenied | Event::Notification
        )
    }
}

impl Registry {
    /// A registry belongs to a single session, including when its grants reach nested calls.
    pub(in crate::run_engine) fn identify(&self, worker: &super::session::Worker) {
        self.member.get_or_init(|| Member {
            agent_id: worker.agent_id.clone(),
            agent_type: worker.agent_type.clone(),
        });
    }

    /// The hooks of this event that hold the run while it waits for them.
    pub(super) fn cut_off(&self, wave: &Wave) -> Vec<Record> {
        let mut records = Vec::new();
        let rows = self.registrations.iter().filter(|row| row.event == wave.event);
        for (index, row) in rows.enumerate() {
            let runs = |handler: &Handler| handler.id == row.id && !handler.background;
            if wave.handlers.iter().any(runs) {
                records.push(super::Handler::new(row, index, None).cancelled());
            }
        }
        records
    }

    pub(in crate::run_engine) fn has(&self, event: Event) -> bool {
        self.entries.contains_key(&event)
    }

    pub(in crate::run_engine) fn capture(entries: Vec<Hook>) -> Result<Self, Fault> {
        let mut registry = Self::default();
        for (index, hook) in entries.into_iter().enumerate() {
            let (registration, matcher, timeout_ms) = hook.admit(index)?;
            registry.entries.entry(registration.event).or_default().push(Entry {
                id: registration.id,
                timeout_ms,
                matcher,
                background: registration.background,
            });
            registry.registrations.push(registration);
        }
        Ok(registry)
    }

    // Background replies may arrive after the next invocation refreshes its callbacks.
    pub(in crate::run_engine) fn refresh(&self, entries: Vec<Hook>) -> Result<Self, Fault> {
        let mut registry = Self::capture(entries)?;
        registry.pending = self.pending.clone();
        Ok(registry)
    }

    pub(in crate::run_engine) fn wave(&self, event: Event, subject: Option<&str>) -> Option<Wave> {
        let handlers = self
            .entries
            .get(&event)?
            .iter()
            .filter_map(|entry| {
                let match_regex = match (&entry.matcher, event.match_field(), subject) {
                    (_, None, _) | (Matcher::Any, _, _) => false,
                    (Matcher::Names(names), Some(_), Some(name)) if names.iter().any(|candidate| candidate == name) => {
                        false
                    }
                    (Matcher::HostRegex, Some(_), Some(_)) => true,
                    _ => return None,
                };
                Some(Handler {
                    id: entry.id,
                    timeout_ms: entry.timeout_ms,
                    background: entry.background,
                    match_regex,
                    fields: if entry.background {
                        vec!["systemMessage", "additionalContext"]
                    } else {
                        output_fields(event)
                    },
                })
            })
            .collect::<Vec<_>>();
        (!handlers.is_empty()).then(|| Wave {
            member: self.member.get().cloned(),
            event,
            subject: subject.map(str::to_owned),
            handlers,
        })
    }

    pub(in crate::run_engine) fn settle(&self, wave: Wave, reply: Reply) -> Result<(Resolution, Vec<HookId>), Fault> {
        let mut pending = wave
            .handlers
            .into_iter()
            .map(|row| (row.id, row))
            .collect::<BTreeMap<_, _>>();
        for id in reply.unmatched {
            if !pending.remove(&id).is_some_and(|handler| handler.match_regex) {
                return Err(Fault::UnknownReceipt);
            }
        }
        if reply.copy_failed {
            if pending.is_empty() || !reply.background.is_empty() || !reply.receipts.is_empty() {
                return Err(Fault::InvalidReceipt);
            }
            return Ok((Resolution::copy_failed(wave.event), Vec::new()));
        }
        for &id in &reply.background {
            if !pending.remove(&id).is_some_and(|handler| handler.background) {
                return Err(Fault::UnknownReceipt);
            }
        }
        let selected = reply.receipts.iter().map(|receipt| receipt.id).collect::<Vec<_>>();
        if pending.len() != selected.len()
            || selected
                .iter()
                .any(|id| !pending.remove(id).is_some_and(|handler| !handler.background))
        {
            return Err(Fault::UnknownReceipt);
        }
        let outcome = super::resolve(wave.event, &self.registrations, &selected, reply.receipts)
            .map_err(|_| Fault::InvalidReceipt)?;
        if !reply.background.is_empty() {
            let mut counts = self.pending.lock().map_err(|_| Fault::InvalidReceipt)?;
            for id in &reply.background {
                let count = counts.entry(*id).or_default();
                *count = count.checked_add(1).ok_or(Fault::InvalidReceipt)?;
            }
        }
        Ok((outcome, reply.background))
    }
}

fn output_fields(event: Event) -> Vec<&'static str> {
    let specific: &[&str] = match event {
        Event::SessionStart
        | Event::PermissionDenied
        | Event::PostToolUseFailure
        | Event::PostCompact
        | Event::PostModelSwitch => &["additionalContext"],
        Event::UserPromptSubmit => &["decision", "reason", "updatedPrompt", "additionalContext"],
        Event::PreToolUse => &["decision", "reason", "updatedArgs", "additionalContext"],
        Event::PermissionRequest => &["decision", "reason", "updatedArgs"],
        Event::PostToolUse => &["decision", "reason", "updatedResult", "additionalContext"],
        Event::PostToolBatch | Event::SubagentStart => &["decision", "reason", "additionalContext"],
        Event::PreCompact => &["decision", "reason", "customInstructions"],
        Event::Stop | Event::SubagentStop | Event::TaskCreated | Event::TaskCompleted | Event::PreModelSwitch => {
            &["decision", "reason"]
        }
        Event::SessionEnd | Event::StopFailure | Event::InstructionsLoaded | Event::Notification => &[],
    };
    let mut fields = vec!["systemMessage", "continue", "stopReason"];
    fields.extend_from_slice(specific);
    fields
}

#[derive(Default, Deserialize)]
#[serde(transparent)]
pub(in crate::run_engine) struct Background(pub(super) Vec<Receipt>);

impl Registry {
    pub(super) fn deliver(&self, batch: Background, delivery: &mut super::admission::Delivery) -> Result<(), Fault> {
        if batch.0.is_empty() {
            return Ok(());
        }
        let mut counts = self.pending.lock().map_err(|_| Fault::InvalidReceipt)?;
        for receipt in batch.0 {
            let id = receipt.id;
            let count = counts.get_mut(&id).ok_or(Fault::UnknownReceipt)?;
            *count = count.checked_sub(1).ok_or(Fault::UnknownReceipt)?;
            let index = usize::try_from(id.0).map_err(|_| Fault::UnknownReceipt)?;
            let event = self.registrations.get(index).ok_or(Fault::UnknownReceipt)?.event;
            let output =
                super::resolve(event, &self.registrations, &[id], vec![receipt]).map_err(|_| Fault::InvalidReceipt)?;
            delivery.append(event, output);
        }
        Ok(())
    }
}

#[cfg(test)]
mod capture_tests {
    use super::*;

    #[test]
    fn callback_ordinal_and_matchers_are_assigned_on_capture() -> Result<(), String> {
        let hooks = serde_json::from_str::<Vec<Hook>>(
            r#"[["PreToolUse",null,false,"read|find",false,null],
                ["PreToolUse","block",true,null,true,42]]"#,
        )
        .map_err(|error| error.to_string())?;
        let registry = Registry::capture(hooks).map_err(|error| format!("{error:?}"))?;
        let wave = registry.wave(Event::PreToolUse, Some("find")).ok_or("missing wave")?;
        let [first, second] = wave.handlers.as_slice() else {
            return Err("wrong count".into());
        };
        assert_eq!((first.id, first.timeout_ms), (HookId(0), 60_000));
        assert_eq!((second.id, second.timeout_ms), (HookId(1), 42));
        assert!(second.match_regex && second.background);
        assert_eq!(second.fields, ["systemMessage", "additionalContext"]);
        assert_eq!(
            registry
                .wave(Event::PreToolUse, Some("other"))
                .map(|w| w.handlers.len()),
            Some(1)
        );
        Ok(())
    }

    #[test]
    fn invalid_capture_cannot_steal_another_slot() {
        let hook = Hook::Capture(Event::Stop, None, false, Some("*".into()), true, None);
        assert!(matches!(Registry::capture(vec![hook]), Err(Fault::InvalidRegistration)));
    }
}
