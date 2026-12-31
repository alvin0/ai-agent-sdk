//! Own one exclusive program activation and the child work it can admit.
mod approval;
pub(in crate::run_engine) mod native;

/// Project only at the boundary, while the caller's argument subtree is still borrowed.
pub(super) trait Publish: Sized {
    fn step(step: super::child::Step<'_>, _parent: &Parent) -> Result<Self, WireFault> {
        Self::publish(Publication::Step { step: Box::new(step) })
    }
    fn publish(value: Publication<'_>) -> Result<Self, WireFault>;
}

impl Publish for String {
    fn publish(value: Publication<'_>) -> Result<Self, WireFault> {
        crate::run_engine::wire::encode(&value)
    }
}
mod call;
mod ending;
mod reply;
pub(in crate::run_engine) use approval::{Answered, Approval};
pub(in crate::run_engine) use call::argument_text;
pub(super) use call::{Arguments, Call};
pub(in crate::run_engine) use ending::Ending;
pub(super) use reply::Reply;

use super::{
    Closed,
    child::{Child, Completion, Config, Effect, Result as ChildResult, Ticket},
    port::{Admit, ChildId, Port, Stop},
    result::{self, Publication},
    retained::{Definition, Store},
};
use crate::{
    run_engine::{
        Fault, SlotId, ToolCall, ToolId, ToolResult,
        protocol::ToolFailure,
        report::{Status, ToolCap},
        thrown::Thrown,
        wire::WireFault,
    },
    tool_output::schema_tree::captured::Schema,
};
use std::{collections::BTreeMap, sync::Arc};

pub(super) struct GrantedTool {
    pub(super) definition: Option<Definition>,
    pub(super) budget_exempt: bool,
    pub(super) config: Config,
    pub(super) output_schema: Option<Arc<Schema>>,
}

struct Active {
    child: Child,
    definition: Definition,
    budget_exempt: bool,
    retain: bool,
    schema: Option<Arc<Schema>>,
}

pub(super) struct Parent {
    pub(super) id: crate::run_engine::EffectId,
    pub(super) tool: ToolId,
    pub(super) slot: SlotId,
    pub(super) place: (u32, u32),
    pub(super) call: String,
    pub(super) max_result_bytes: Option<u64>,
    pub(super) calls: ToolCap,
}

pub(in crate::run_engine) struct Summary {
    /// The calls that the ledger of the run counts.
    pub(in crate::run_engine) started: u32,
    pub(in crate::run_engine) charged: u32,
    pub(in crate::run_engine) conclusion: Option<String>,
    pub(in crate::run_engine) fatal: Option<Thrown>,
    /// Why a lifecycle hook stopped the run during a child.
    pub(in crate::run_engine) stop: Option<String>,
    /// The child that ignored the end of its program and still runs.
    pub(in crate::run_engine) open: Option<String>,
}

pub(super) struct Work {
    parent: Parent,
    allowed: BTreeMap<String, GrantedTool>,
    port: Port<String>,
    active: Option<Active>,
    remaining: Option<u32>,
    sequence: u32,
    charged: u32,
    conclusion: Option<String>,
    fatal: Option<Thrown>,
    stop: Option<String>,
    ending: Ending,
    pub(super) approval: approval::Wait,
}

impl Work {
    pub(super) fn new(
        maximum: u16,
        allowed: BTreeMap<String, GrantedTool>,
        remaining: Option<u32>,
        parent: Parent,
    ) -> Result<Self, Fault> {
        let port = Port::new(maximum, allowed.keys().cloned()).map_err(|_| Fault::InvalidConfig)?;
        Ok(Self {
            parent,
            allowed,
            port,
            remaining,
            active: None,
            sequence: 0,
            charged: 0,
            conclusion: None,
            fatal: None,
            stop: None,
            ending: Ending::failed(None),
            approval: approval::Wait::default(),
        })
    }

    pub(super) fn call<T: Publish>(&mut self, call: Call<'_>) -> Result<T, WireFault> {
        let access = self.port.request(&call.name, &call.name);
        let Admit::Execute(child_id) = access else {
            return refusal(access);
        };
        if let Some(error) = call.authority_error {
            self.port.settled(child_id).map_err(port_fault)?;
            self.authority_failed(error);
            return T::publish(Publication::Fatal { error });
        }
        let Some(granted) = self.allowed.get(&call.name) else {
            return Err(WireFault::Run(Fault::InvalidConfig));
        };
        let Some(definition) = call.generation.filter(|value| Some(*value) == granted.definition) else {
            self.port.settled(child_id).map_err(port_fault)?;
            if granted.definition.is_none() && call.generation.is_none() {
                let message = format!("no tool named \"{}\" is available", call.name);
                return reject("UNKNOWN_TOOL", message);
            }
            return refusal(self.port.stop(Stop::StaleBefore(call.name)));
        };
        let Some(arguments) = call.arguments.valid() else {
            self.port.settled(child_id).map_err(port_fault)?;
            return reject(
                crate::agent_loop::program_constants::INVALID_ARGUMENTS,
                "tool arguments must be JSON within the size limit".into(),
            );
        };
        self.sequence = self.sequence.checked_add(1).ok_or(WireFault::Run(Fault::IdExhausted))?;
        let call_id = format!("{}:{}", self.parent.call, self.sequence);
        // A plain host capability has no parser or classifier. There is
        // no intervening host work that can revoke it before dispatch.
        let plain = call.plain_arguments
            && granted.config.callbacks.is_empty()
            && granted.config.lifecycle.is_none()
            && !granted.config.broker
            && !granted.config.checkpoint
            && (granted.budget_exempt || self.remaining != Some(0));

        let request = ToolCall {
            call_id,
            tool_name: call.name,
            raw_arguments: if plain {
                String::new()
            } else {
                crate::js_json_utf16::decode_with(arguments.get().to_owned(), false)
            },
        };
        let child = Child::new(
            child_id,
            (self.parent.slot, definition.tool),
            request,
            granted.config.clone(),
        );
        self.ending = Ending::failed(None);
        self.approval = approval::Wait::default();
        self.active = Some(Active {
            child,
            definition,
            budget_exempt: granted.budget_exempt,
            retain: call.retain,
            schema: granted.output_schema.clone(),
        });
        self.issue(child_id, plain.then_some(arguments))
    }

    fn issue<T: Publish>(
        &mut self,
        child_id: ChildId,
        plain: Option<&serde_json::value::RawValue>,
    ) -> Result<T, WireFault> {
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if plain.is_some() {
            self.port.dispatch(child_id).map_err(port_fault)?;
            if !active.budget_exempt {
                charge(&mut self.charged, &mut self.remaining)?;
            }
        }
        let step = active.child.start(plain).map_err(WireFault::Run)?;
        T::step(step, &self.parent)
    }

    pub(super) fn resume<T: Publish>(&mut self, reply: Reply, store: &mut Store) -> Result<T, WireFault> {
        let Some(active) = self.active.as_mut() else {
            return Err(WireFault::Run(Fault::CompletionOrder));
        };
        if active.child.identity() != reply.child || !active.child.accepts(reply.ticket, reply.completion.as_ref()) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        if let Some(completion) = &reply.completion {
            self.approval.receive(completion, reply.closed.is_some());
        }
        if let Some(error) = reply.authority_error {
            self.authority_failed(error);
            return T::publish(Publication::Fatal { error });
        }
        if let Some(closed) = reply.closed {
            let step = match &reply.fault {
                None => active.child.cut_off(reply.completion).map_err(WireFault::Run)?,
                Some(_) => None,
            };
            let Some(step) = step else {
                return self.cut(closed, reply.fault);
            };
            return T::step(step, &self.parent);
        }
        let completion = reply.completion.ok_or(WireFault::Run(Fault::CompletionKind))?;
        if reply.generation != Some(active.definition) {
            let name = active.child.call.tool_name.clone();
            self.active.take();
            self.port.settled(reply.child).map_err(port_fault)?;
            return self.refuse(Stop::StaleDuring(name));
        }
        if matches!(completion, Completion::Prepared { .. }) && !active.budget_exempt && self.remaining == Some(0) {
            self.active.take();
            self.port.settled(reply.child).map_err(port_fault)?;
            return self.refuse(Stop::Budget);
        }
        let mut step = active.child.resume(reply.ticket, completion).map_err(WireFault::Run)?;
        self.approval.finish(step.answered.take());
        self.approval.issue(step.effect.as_mut());
        let dispatch = matches!(step.effect, Some(Effect::Execute { .. }));
        let child = step.child;
        if let Some(output) = step.done.take() {
            return self.complete(child, output, (reply.at, store));
        }
        if dispatch {
            self.port.dispatch(child).map_err(port_fault)?;
            if !active.budget_exempt {
                charge(&mut self.charged, &mut self.remaining)?;
            }
        }
        T::step(step, &self.parent)
    }

    fn complete<T: Publish>(
        &mut self,
        id: ChildId,
        output: ChildResult,
        (at, store): (u64, &mut Store),
    ) -> Result<T, WireFault> {
        self.port.settled(id).map_err(port_fault)?;
        let Active {
            definition,
            child,
            retain,
            schema,
            ..
        } = self.active.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let (name, call_id) = (child.call.tool_name, child.call.call_id);
        // The call that exceeds the cap still runs, but the run ends there.
        if self.parent.calls.refuses(self.sequence) {
            return self.refuse(Stop::Ledger);
        }
        let publication = match output {
            ChildResult::Completed { result } => {
                let result = result
                    .bound_retention(self.parent.max_result_bytes)
                    .map_err(WireFault::Run)?;
                self.ending = Ending {
                    status: if result.is_error {
                        Status::Error
                    } else {
                        Status::Success
                    },
                    failure: result.error.clone(),
                };
                self.record_conclusion(&name, &result);
                let retention = retain.then(|| {
                    (
                        result::Retention {
                            source: result::Source {
                                owner: self.parent.tool,
                                tool: definition,
                                name: name.clone(),
                                child: call_id,
                                parent: self.parent.call.clone(),
                            },
                            at,
                        },
                        store,
                    )
                });
                let result = result::expose(result, (&name, schema.as_deref()), retention)?;
                Publication::Completed {
                    retained: result.retained_handle().cloned(),
                    result,
                }
            }
            ChildResult::Fatal(thrown) => {
                self.port.stop(Stop::Fatal);
                self.ending = Ending::failed(Some(thrown.failure()));
                let error = thrown.error;
                self.fatal = Some(thrown);
                Publication::ToolFailed { error }
            }
            ChildResult::Stopped { message } => return self.stopped(message),
        };
        T::publish(publication)
    }

    fn record_conclusion(&mut self, name: &str, result: &ToolResult) {
        if !result.is_error && result.concludes_turn == Some(true) && self.conclusion.is_none() {
            self.conclusion = Some(name.to_owned());
        }
    }

    pub(super) const fn ending(&self) -> &Ending {
        &self.ending
    }

    pub(super) fn active_trace(&self) -> Option<(&str, &str, &str)> {
        let call = &self.active.as_ref()?.child.call;
        Some((&self.parent.call, &call.call_id, &call.tool_name))
    }

    pub(super) fn authority_failed(&mut self, error: u32) {
        self.port.stop(Stop::Authority);
        self.fatal.get_or_insert_with(|| Thrown::retained(error, None));
    }

    pub(super) const fn fatal(&self) -> Option<&Thrown> {
        self.fatal.as_ref()
    }

    pub(super) const fn is_stopped(&self) -> bool {
        self.port.is_stopped()
    }

    pub(super) fn finish(self) -> Summary {
        Summary {
            started: self.sequence,
            charged: self.charged,
            conclusion: self.conclusion,
            fatal: self.fatal,
            stop: self.stop,
            open: self.active.map(|active| active.child.call.call_id),
        }
    }
}

fn charge(charged: &mut u32, remaining: &mut Option<u32>) -> Result<(), WireFault> {
    *charged = charged.checked_add(1).ok_or(WireFault::Run(Fault::IdExhausted))?;
    if let Some(left) = remaining {
        *left = left.checked_sub(1).ok_or(WireFault::Run(Fault::InvalidConfig))?;
    }
    Ok(())
}

fn port_fault(_: super::port::Fault) -> WireFault {
    WireFault::Run(Fault::CompletionOrder)
}

fn reject<T: Publish>(code: &'static str, message: String) -> Result<T, WireFault> {
    T::publish(Publication::Rejected {
        ok: false,
        code,
        message,
    })
}

fn refusal<T: Publish>(refusal: Admit) -> Result<T, WireFault> {
    let Admit::Refuse { code, message } = refusal else {
        return Err(WireFault::Run(Fault::CompletionOrder));
    };
    reject(code, message)
}

#[cfg(test)]
mod tests;
