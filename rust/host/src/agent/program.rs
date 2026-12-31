//! Connect one exclusive executor to the ordinary tool driver. No task outlives its parent.
mod deadline;
use super::{Resources, agent, cancellation::Signals, work::Work};
use crate::{
    Cancel, Error, Event, PreparedTool, ToolMode, ToolReview,
    code_mode::{AgentProgram, CodeModeError, Invocation, NestedToolResult, now},
    core::{
        code_mode::{ChildCall, ChildPort, ProgramStart},
        run_engine::{
            SlotId,
            agent::{
                Packet,
                programs::{ChildPacket, ChildTicket, ProgramStep},
            },
        },
    },
};
use serde_json::Value;
use std::{collections::BTreeMap, pin::Pin};
use tokio::sync::{mpsc, oneshot};

pub(super) type Alarm = Pin<Box<dyn Future<Output = ()> + Send>>;
pub(super) struct Outer(deadline::Clock);

type Grant = (Start, Option<deadline::Clock>);
type Start = Result<ProgramStart, CodeModeError>;
type Reply = Result<NestedToolResult, CodeModeError>;

pub(super) struct Launches {
    sender: mpsc::Sender<Command>,
    slots: BTreeMap<SlotId, oneshot::Sender<Grant>>,
    active: Option<Start>,
}

pub(super) fn prepare(
    (host, tools): (&Resources, &super::Tools),
    (slot, review): (SlotId, &mut ToolReview),
    launches: &mut Option<Box<Launches>>,
    exclusive: &dyn Fn() -> bool,
) -> Result<PreparedTool, Error> {
    if let Some(parent) = review.context.parent_call_id.clone()
        && let Some(control) = review.child(&parent)?
    {
        return Ok(control);
    }
    if let Some(launches) = launches
        && let Some(program) = host.programs.iter().find(|p| p.policy.name() == review.tool_name)
    {
        return launches.prepare(program, slot, review);
    }
    let tool = tools
        .get(&review.tool_name)
        .ok_or_else(|| Error::host("missing tool handle"))?;
    tool.prepare_with_policy(review.args.clone(), review.context.clone(), &|| {
        exclusive() || host.handlers.rewrites_arguments(review)
    })
}

fn failure(error: CodeModeError) -> Error {
    Error::Tool {
        code: error.code,
        message: error.message,
    }
}

impl Launches {
    pub(super) fn capture(&mut self, session: &agent::Session, packet: &mut Packet) {
        if let Some(start) = session.program_start(packet) {
            self.active = Some(start);
        }
    }
    pub(super) fn launch(&mut self, slot: SlotId, limit: Option<std::time::Duration>) -> Result<Option<Outer>, Error> {
        let Some(waiter) = self.slots.remove(&slot) else {
            return Ok(None);
        };
        let start = self.active.take().ok_or_else(|| Error::host("missing program grant"))?;
        let clock = limit.map(|duration| deadline::open(duration).0);
        waiter
            .send((start, clock.clone()))
            .map_err(|_| Error::host("missing program body"))?;
        Ok(clock.map(Outer))
    }
    fn prepare(&mut self, program: &AgentProgram, slot: SlotId, review: &ToolReview) -> Result<PreparedTool, Error> {
        let input = program.prepare(review).map_err(failure)?;
        let (tx, rx) = oneshot::channel();
        self.slots.insert(slot, tx);
        let program = program.clone();
        let sender = self.sender.clone();
        Ok(PreparedTool::new(ToolMode::Exclusive, async move {
            let (start, timer) = rx.await.map_err(|_| Error::host("retired program"))?;
            execute(program, input, (start.map_err(failure)?, timer), sender).await
        }))
    }
}

impl Outer {
    pub(super) fn alarm(&self) -> Alarm {
        let clock = self.0.clone();
        Box::pin(async move { deadline::elapsed(clock.subscribe()).await })
    }

    pub(super) fn due(&self) -> Option<tokio::time::Instant> {
        self.0.borrow().alarm
    }
}

async fn execute(
    program: AgentProgram,
    input: Invocation,
    (start, outer): (ProgramStart, Option<deadline::Clock>),
    sender: mpsc::Sender<Command>,
) -> Result<Value, Error> {
    let ms = program.policy.limits().wall_ms;
    let (clock, _) = deadline::open(std::time::Duration::from_millis(ms.into()));
    let mut port = Transport {
        sender,
        outer,
        clock,
        parent: input.id().to_owned(),
        ended: Cancel::new(),
        pending: None,
    };
    let result = program.run(start, input, &mut port).await;
    port.close();
    if let Some(child) = port.pending.take() {
        // The body owns the parent's scheduler ticket until its last child has retired.
        child
            .await
            .map_err(|_| Error::host("program child retired without a receipt"))?
            .ok();
    }
    result.map_err(failure)
}

struct Transport {
    sender: mpsc::Sender<Command>,
    parent: String,
    clock: deadline::Clock,
    outer: Option<deadline::Clock>,
    pending: Option<oneshot::Receiver<Reply>>,
    ended: Cancel,
}

impl Transport {
    fn close(&self) {
        self.ended.cancel("the program has ended");
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        self.close();
    }
}

impl ChildPort for Transport {
    fn send(&mut self, call: ChildCall) -> Pin<Box<dyn Future<Output = Reply> + Send + '_>> {
        Box::pin(async move {
            if self.pending.is_some() {
                return Err(ChildCall::busy());
            }
            let (reply, rx) = oneshot::channel();
            let waiter = Waiter {
                reply,
                clock: self.clock.clone(),
                outer: self.outer.clone(),
                ended: self.ended.clone(),
            };
            let command = Command {
                call,
                waiter,
                parent: self.parent.clone(),
            };
            self.sender.send(command).await.map_err(|_| CodeModeError::aborted())?;
            let result = self.pending.insert(rx).await;
            self.pending = None;
            result.map_err(|_| CodeModeError::aborted())?
        })
    }
    fn deadline(&self) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(deadline::elapsed(self.clock.subscribe()))
    }

    fn now(&self) -> u64 {
        now()
    }
}

struct Command {
    call: ChildCall,
    parent: String,
    waiter: Waiter,
}

struct Waiter {
    ended: Cancel,
    reply: oneshot::Sender<Reply>,
    clock: deadline::Clock,
    outer: Option<deadline::Clock>,
}

pub(super) struct Driver {
    receiver: mpsc::Receiver<Command>,
    pending: Option<(Waiter, ChildTicket)>,
    pub(super) run_id: Option<String>,
    work: Work,
}

impl Waiter {
    fn update(&self, waiting: bool) {
        deadline::update(&self.clock, waiting);
        if let Some(clock) = &self.outer {
            deadline::update(clock, waiting)
        }
    }
}

impl Driver {
    pub(super) fn open(host: &Resources, work: &mut Work) -> Option<Box<Self>> {
        if host.programs.is_empty() {
            return None;
        }
        let (sender, receiver) = mpsc::channel(1);
        work.tools.programs = Some(Box::new(Launches {
            sender,
            slots: BTreeMap::new(),
            active: None,
        }));
        Some(Box::new(Self {
            receiver,
            pending: None,
            run_id: None,
            work: Work::default(),
        }))
    }

    async fn next(
        &mut self,
        state: &mut agent::Session,
        host: &Resources,
        signals: &Signals,
    ) -> Result<(Waiter, ChildPacket), Error> {
        if self.pending.is_none() {
            let command = self
                .receiver
                .recv()
                .await
                .ok_or_else(|| Error::host("missing program"))?;
            self.work = Work::default();
            self.work.tools.parent = Some(command.parent);
            self.work.tools.requests.run_id.clone_from(&self.run_id);
            let packet = state.call_child(command.call, &host.clock.now().at)?;
            return Ok((command.waiter, packet));
        }
        let (waiter, ticket) = self.pending.as_ref().ok_or_else(|| Error::host("missing child"))?;
        let receipt = tokio::select! {
            biased;
            _=waiter.ended.cancelled(),if !ticket.drain()=>None,
            reply=self.work.perform_for(host,signals,&waiter.ended)=>Some(reply?.replies.pop()
                .ok_or_else(||Error::host("missing child receipt"))?),
        };
        let (waiter, ticket) = self.pending.take().ok_or_else(|| Error::host("missing child"))?;
        host.handlers.deliver_hooks(state)?;
        let stamp = host.clock.now();
        let at = (stamp.at.as_str(), now());
        let packet = match receipt {
            Some(reply) if waiter.ended.reason().is_none() => state.resume_child(ticket, reply, at)?,
            other => state.end_child(ticket, other, at)?,
        };
        Ok((waiter, packet))
    }

    fn accept(&mut self, waiter: Waiter, step: ProgramStep) {
        match step {
            ProgramStep::Perform {
                ticket,
                effect,
                waiting,
            } => {
                waiter.update(waiting);
                self.pending = Some((waiter, ticket));
                self.work.effects.push_back(*effect);
            }
            ProgramStep::Return(result) => {
                self.work = Work::default();
                waiter.update(false);
                let _sent = waiter.reply.send(result);
            }
        }
    }
}

pub(super) async fn drive(
    driver: &mut Option<Box<Driver>>,
    state: &mut agent::Session,
    host: &Resources,
    signals: &Signals,
) -> Result<Vec<Event>, Error> {
    let driver = driver.as_mut().ok_or_else(|| Error::host("no program port"))?;
    loop {
        let (waiter, packet) = driver.next(state, host, signals).await?;
        driver.accept(waiter, packet.step);
        if !packet.events.is_empty() {
            return Ok(packet.events);
        }
    }
}
