//! Convert a typed publication into host work after the coordinator has
//! committed the entire wave. A late wake can supersede a terminal response.
use super::super::{
    commands::replies::{Replies, Shape},
    local_loop::Waiting,
};
use super::{Entry, Error, Fault, ManagedFault, Member, MemberId, Team, WireFault, coordinator};
use crate::run_engine::{
    EffectId,
    session::{
        agent::{Packet, ToolSchema},
        publication,
    },
};
use std::mem::take;

/// A pause can be released by the corresponding timer or an earlier wake.
pub struct Pause {
    /// A model mutation joining the same write queue as public board callers.
    pub task: Option<super::TaskControl>,
    /// A tool paused for an application store, otherwise absent.
    pub store: Option<super::StoreTool>,
    /// Steering interrupts only a parked lead wait. Other timers have no interruption signal.
    pub steering: Option<crate::run_engine::agent::Cancel>,
    pub(super) effect: Option<EffectId>,
    /// No duration means only an external wake can release the member.
    pub delay_ms: Option<f64>,
}

/// A cancellation request followed by a required acknowledgment.
pub struct Cancellation {
    /// Members whose outstanding work must be stopped before acknowledgment.
    pub targets: Vec<Member>,
    pub(super) kind: Kind,
}

pub(super) enum Kind {
    Lead(Box<Dispatch>),
    Close(Member, coordinator::closing::CancellationId),
    Redirect(coordinator::redirects::Cancellation),
}

/// An effect or a final result for one member.
pub struct Dispatch {
    /// Address and generation of the request.
    pub member: Member,
    /// A result can be published to the caller after the last wake in its generation.
    pub settled: bool,
    /// Session effects or the error that refused this member's receipt.
    pub packet: Result<Packet, Error>,
    /// Timer to arm while waiting for another member.
    pub pause: Option<Pause>,
    /// Additional tools available for this model request.
    pub tools: Vec<ToolSchema>,
}

/// A committed group of effects, in coordinator order.
#[derive(Default)]
pub struct Batch {
    /// Replies to current work and wakes for earlier waits.
    pub dispatches: Vec<Dispatch>,
    /// Cancellations before further work.
    pub cancellations: Vec<Cancellation>,
    /// Members to start once the previous replies have been delivered.
    pub ready: Vec<Member>,
    /// Sessions released by closing or by retention policy.
    pub removed: Vec<Member>,
}

#[derive(Default)]
pub(in crate::run_engine::session::team_sessions) struct Output {
    rows: Vec<Row>,
    pub(super) timer: Option<EffectId>,
}

struct Row {
    id: MemberId,
    packet: Result<Packet, Error>,
    waiting: Option<Waiting>,
    tools: Vec<ToolSchema>,
}

impl Replies for Output {
    fn member(&mut self, id: MemberId, wave: publication::Publication<'_>, shape: Shape<'_>) -> Result<(), WireFault> {
        let tools = shape
            .schemas
            .into_iter()
            .flat_map(|owner| owner.model_tools(id))
            .map(|schema| ToolSchema {
                name: schema.name.clone(),
                description: schema.description.clone(),
                parameters: schema.parameters.clone(),
                timeout: None,
            })
            .collect();
        self.rows.push(Row {
            id,
            packet: Ok(publication::owned(wave)?),
            waiting: shape.waiting,
            tools,
        });
        Ok(())
    }

    fn failure(&mut self, id: MemberId, error: WireFault) -> Result<(), WireFault> {
        self.rows.push(Row {
            id,
            packet: Err(error.into()),
            waiting: None,
            tools: Vec::new(),
        });
        Ok(())
    }

    fn park(&mut self, id: MemberId, waiting: Waiting) -> Result<(), ManagedFault> {
        let packet = Packet {
            hook: None,
            effects: Vec::new(),
            events: Vec::new(),
            model_wait_ms: None,
            estimate_usage: None,
            end: None,
        };
        self.rows.push(Row {
            id,
            packet: Ok(packet),
            waiting: Some(waiting),
            tools: Vec::new(),
        });
        Ok(())
    }

    fn idle(&mut self, id: MemberId, remaining: Option<f64>) -> Result<(), ManagedFault> {
        if let Some(ms) = remaining {
            let effect = self.timer.ok_or(WireFault::Run(Fault::CompletionOrder))?;
            self.park(id, Waiting::listen(effect, Some(ms)))?;
        }
        Ok(())
    }
}

impl Team {
    pub(super) fn finish(&mut self, mut output: Output, mut ready: Vec<MemberId>) -> Result<Batch, Error> {
        self.state
            .drain_wakes::<Output>(&mut ready, |woke| output.rows.extend(woke.rows))?;
        let mut batch = Batch::default();
        let state = &mut self.state.0;
        for row in take(&mut state.admissions) {
            self.entries.insert(
                row.member,
                Entry {
                    name: row.name,
                    instructions: row.instructions,
                    boundary: 0,
                },
            );
        }
        state.activations.clear();
        for redirect in take(&mut state.redirects) {
            batch.cancellations.push(Cancellation {
                targets: vec![Member(redirect.member, redirect.retiring)],
                kind: Kind::Redirect(redirect),
            });
        }
        for id in take(&mut state.removed) {
            self.configured.remove(&id);
            self.entries.remove(&id);
            batch.removed.push(Member(id, Default::default()));
        }
        for row in output.rows {
            let member = self.current(row.id);
            batch
                .dispatches
                .push(self.dispatch(member, row, &mut batch.cancellations));
        }
        batch.ready = ready.into_iter().map(|id| self.current(id)).collect();
        Ok(batch)
    }

    fn dispatch(&mut self, member: Member, mut row: Row, cancels: &mut Vec<Cancellation>) -> Dispatch {
        if let Ok(packet) = &mut row.packet
            && let Some(entry) = self.entries.get(&row.id)
            && let Some(session) = self.state.0.sessions.get(&row.id)
        {
            packet.attach_projection(session);
            packet.attach_messages(&session.history, entry.boundary);
        }
        if member == Member::lead() {
            self.join.steering = None;
        }
        let pause = row.waiting.map(|wait| {
            if let Some(close) = wait.cancellation {
                cancels.push(Cancellation {
                    targets: vec![self.current(close.target)],
                    kind: Kind::Close(member, close.cancellation),
                });
            }
            if let Some(group) = wait.dismissal {
                let targets = group.targets.into_iter().map(|id| self.current(id)).collect();
                cancels.push(Cancellation {
                    targets,
                    kind: Kind::Close(member, group.cancellation),
                });
            }
            let steering = self.bind_steering(member, wait.effect);
            Pause {
                steering,
                task: wait.task.map(|control| *control),
                store: wait.memory.map(|op| super::StoreTool::new(wait.effect, *op)),
                effect: Some(wait.effect),
                delay_ms: wait.delay_ms,
            }
        });
        let settled = member == Member::lead()
            || !self
                .state
                .0
                .managed
                .as_ref()
                .is_some_and(|owner| owner.awaiting_wake(row.id));
        Dispatch {
            member,
            settled,
            packet: row.packet,
            pause,
            tools: row.tools,
        }
    }
}
