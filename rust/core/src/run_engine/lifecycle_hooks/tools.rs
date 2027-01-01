//! Tool lifecycle waves. Only the selected replacement crosses back to the
//! parser. A permission rewrite begins a read-only review of that capability.
use super::{
    Decision, Event,
    admission::Delivery,
    dispatch::{Registry, Reply, Wave},
    work::{Run, accept_delivery},
};
use crate::run_engine::{
    AgentRun, Fault, Step,
    authorization::{Answer, Before, Permission, Source},
    tool_batch::HostValueId,
    tool_policy::{Effect, Fault as PolicyFault, Notice},
};
use std::sync::Arc;

pub(in crate::run_engine) struct Hooks {
    registry: Arc<Registry>,
    before: Option<Wave>,
    permission: Option<Wave>,
    denied: Option<Wave>,
    approval: Option<(Wave, Notice)>,
    pending: Option<Pending>,
    delivery: Option<Delivery>,
    ask: Option<Option<String>>,
}

enum Pending {
    Wave(Wave, Intent),
    Parse(Choice),
}

pub(in crate::run_engine) enum Intent {
    Before {
        review: bool,
    },
    Permission,
    Denied(Effect),
    /// Finish an undecided permission wave after notifying, then parse any replacement.
    Approval(Option<Effect>),
}

struct Choice {
    intent: Intent,
    decision: Option<Decision>,
    reason: Option<String>,
}

pub(in crate::run_engine) enum Next {
    Dispatch(Effect),
    InvalidArguments,
    Begin {
        review: bool,
        replacement: Option<HostValueId>,
    },
    Deny(Before),
    Permission(Permission),
    /// The effect that waited for the hook.
    Resume(Effect),
    Stop(String),
}

impl Run {
    pub(in crate::run_engine) fn tool_hooks(&self, name: &str) -> Option<Box<Hooks>> {
        self.registry.tool_hooks(name)
    }

    pub(in crate::run_engine) fn hears_tool(&self, name: &str) -> bool {
        let events = [
            Event::PreToolUse,
            Event::PermissionRequest,
            Event::PermissionDenied,
            Event::PostToolUse,
            Event::PostToolUseFailure,
        ];
        events
            .into_iter()
            .any(|event| self.registry.wave(event, Some(name)).is_some())
    }
}

impl Registry {
    pub(in crate::run_engine) fn tool_hooks(self: &Arc<Self>, name: &str) -> Option<Box<Hooks>> {
        let wave = |event| self.wave(event, Some(name));
        let before = wave(Event::PreToolUse);
        let permission = wave(Event::PermissionRequest);
        let denied = wave(Event::PermissionDenied);
        if before.is_none() && permission.is_none() && denied.is_none() {
            return None;
        }
        Some(Box::new(Hooks {
            registry: Arc::clone(self),
            before,
            permission,
            denied,
            approval: None,
            pending: None,
            delivery: None,
            ask: None,
        }))
    }

    /// The same approval notice precedes the application's permission interceptors
    /// for ordinary calls and children of programs.
    pub(in crate::run_engine) fn policy_hooks(self: &Arc<Self>, name: &str, broker: bool) -> Option<Box<Hooks>> {
        let kind = "approval-pending";
        let hooks = self.tool_hooks(name);
        if !broker {
            return hooks;
        }
        let Some(wave) = self.wave(Event::Notification, Some(kind)) else {
            return hooks;
        };
        let notice = Notice {
            notification_type: kind,
            message: format!("Awaiting approval for {name}"),
        };
        let mut hooks = hooks.unwrap_or_else(|| {
            Box::new(Hooks {
                registry: Arc::clone(self),
                before: None,
                permission: None,
                denied: None,
                approval: None,
                pending: None,
                delivery: None,
                ask: None,
            })
        });
        hooks.approval = Some((wave, notice));
        Some(hooks)
    }
}

impl Hooks {
    /// Foreground handlers that may change the parsed arguments. An unconditional
    /// match needs no host predicates. Other expressions belong to the host.
    pub(in crate::run_engine) fn rewriters(&self) -> (bool, Vec<u32>) {
        let mut predicates = Vec::new();
        let waves = self.before.iter().chain(&self.permission);
        let handlers = waves.flat_map(|wave| &wave.handlers);
        for handler in handlers.filter(|handler| !handler.background) {
            if !handler.match_regex {
                return (true, Vec::new());
            }
            predicates.push(handler.id.0);
        }
        (!predicates.is_empty(), predicates)
    }

    pub(in crate::run_engine) fn permissions(&self) -> (bool, bool) {
        (
            self.permission.is_some() || self.approval.is_some(),
            self.denied.is_some(),
        )
    }

    pub(in crate::run_engine) fn asks(&self) -> bool {
        self.ask.is_some()
    }

    pub(in crate::run_engine) fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    /// The hooks that run now.
    pub(in crate::run_engine) fn running(&self) -> Option<&Wave> {
        match &self.pending {
            Some(Pending::Wave(wave, _)) => Some(wave),
            _ => None,
        }
    }

    pub(in crate::run_engine) fn start(
        &mut self,
        intent: Intent,
        args: HostValueId,
        (reason, by): (Option<String>, Option<Source>),
    ) -> Option<Effect> {
        let (wave, notice) = match &intent {
            Intent::Before { .. } => (self.before.clone()?, None),
            Intent::Permission if self.permission.is_none() => {
                return self.start(Intent::Approval(None), args, (None, None));
            }
            Intent::Permission => (self.permission.clone()?, None),
            Intent::Denied(_) => (self.denied.clone()?, None),
            Intent::Approval(_) => self.approval.clone().map(|(wave, notice)| (wave, Some(notice)))?,
        };
        self.pending = Some(Pending::Wave(wave.clone(), intent));
        Some(Effect::Hook {
            args,
            wave,
            reason,
            by,
            notice,
        })
    }

    pub(in crate::run_engine) fn settle(&mut self, reply: Reply, args: HostValueId) -> Result<Next, PolicyFault> {
        let Some(Pending::Wave(wave, intent)) = self.pending.take() else {
            return Err(PolicyFault::HookOrder);
        };
        let event = wave.event;
        let (mut result, _) = self.registry.settle(wave, reply).map_err(|_| PolicyFault::HookOrder)?;
        let stop = result.stop.take();
        let replacement = result.args.take();
        let arguments = result.arguments.take();
        let (decision, reason) = result
            .decision
            .take()
            .map_or((None, None), |(decision, reason)| (Some(decision), reason));
        let delivery = self.delivery.get_or_insert_with(Delivery::default);
        delivery.append(event, result);
        if let Some(message) = stop {
            return Ok(Next::Stop(message));
        }
        let parse = replacement.map(|handle| Effect::ParseHook {
            handle: handle.0,
            arguments,
        });
        match intent {
            Intent::Permission if decision.is_none() && self.approval.is_some() => self
                .start(Intent::Approval(parse), args, (None, None))
                .map(Next::Dispatch)
                .ok_or(PolicyFault::HookOrder),
            Intent::Approval(retained) => self.choose(
                Choice {
                    intent: Intent::Permission,
                    decision: None,
                    reason: None,
                },
                retained,
            ),
            intent => self.choose(
                Choice {
                    intent,
                    decision,
                    reason,
                },
                parse,
            ),
        }
    }

    fn choose(&mut self, choice: Choice, parse: Option<Effect>) -> Result<Next, PolicyFault> {
        if let Some(parse) = parse
            && !matches!(choice.intent, Intent::Before { review: true } | Intent::Denied(_))
            && !matches!(choice.decision, Some(Decision::Deny | Decision::Abort))
        {
            self.pending = Some(Pending::Parse(choice));
            return Ok(Next::Dispatch(parse));
        }
        self.apply(choice, None)
    }

    pub(in crate::run_engine) fn parsed(&mut self, args: Option<HostValueId>) -> Result<Next, PolicyFault> {
        let Some(Pending::Parse(choice)) = self.pending.take() else {
            return Err(PolicyFault::HookOrder);
        };
        match args {
            Some(args) => self.apply(choice, Some(args)),
            None => Ok(Next::InvalidArguments),
        }
    }

    fn apply(&mut self, choice: Choice, replacement: Option<HostValueId>) -> Result<Next, PolicyFault> {
        let Choice {
            intent,
            decision,
            reason,
        } = choice;
        let by = Some(Source::Hook);
        Ok(match intent {
            Intent::Before { review } => match decision {
                Some(Decision::Deny) => Next::Deny(Before::Deny {
                    reason: reason.unwrap_or_else(|| "tool denied by hook".into()),
                    by,
                }),
                None | Some(Decision::Allow | Decision::Ask) => {
                    self.ask = (decision == Some(Decision::Ask)).then_some(reason);
                    Next::Begin { review, replacement }
                }
                _ => return Err(PolicyFault::HookOrder),
            },
            Intent::Permission => {
                let decision = match decision {
                    None => Answer::Abstain,
                    Some(Decision::Deny) => Answer::Deny,
                    Some(Decision::Allow) => Answer::Allow,
                    Some(Decision::Abort) => Answer::Abort,
                    _ => return Err(PolicyFault::HookOrder),
                };
                Next::Permission(Permission {
                    decision,
                    reason,
                    by,
                    updated_args: replacement,
                    deferred: false,
                })
            }
            Intent::Denied(effect) => Next::Resume(effect),
            Intent::Approval(_) => return Err(PolicyFault::HookOrder),
        })
    }

    pub(in crate::run_engine) fn combine(&mut self, inner: Before) -> Before {
        match (self.ask.take(), inner) {
            (Some(reason), Before::Allow) => Before::Ask { reason, kept: false },
            (_, decision) => decision,
        }
    }

    pub(in crate::run_engine) fn take_delivery(&mut self) -> Option<Delivery> {
        self.delivery.take()
    }
}

impl AgentRun {
    pub(in crate::run_engine) fn accept_tool_hooks(
        &mut self,
        step: &mut Step,
        mut delivery: Delivery,
    ) -> Result<(), Fault> {
        let run = self.lifecycle.as_ref().ok_or(Fault::CompletionOrder)?;
        delivery.conversation_id.clone_from(&run.conversation_id);
        let run_id = run.run_id.clone();
        let position = (Some(self.config.turn), Some(self.steps));
        step.events.extend(accept_delivery(self, delivery, &run_id, position));
        Ok(())
    }
}
