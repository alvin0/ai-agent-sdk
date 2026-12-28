//! Demand for a private provider body. The HTTP task owns the decoder, wire
//! translator, limits and attempt evidence for the lifetime of the exchange.
use crate::io::bridge::{BridgeTask, Effect, Op, Step};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

/// The executor can cancel a suspended body independently of its current reader.
pub struct Feed {
    stream: Weak<RefCell<Option<Stream>>>,
    sample: Rc<Cell<Option<f64>>>,
}

impl Feed {
    pub(crate) fn new(stream: &Rc<RefCell<Option<Stream>>>, sample: &Rc<Cell<Option<f64>>>) -> Self {
        Self {
            stream: Rc::downgrade(stream),
            sample: Rc::clone(sample),
        }
    }

    pub(crate) fn advance(&self, bytes: Option<Vec<u8>>, now: f64) -> Packet {
        let Some(owner) = self.stream.upgrade() else {
            return Packet::External;
        };
        let Ok(mut slot) = owner.try_borrow_mut() else {
            return Packet::External;
        };
        let Some(stream) = slot.as_mut() else {
            return Packet::External;
        };
        self.sample.set(Some(now));
        let response = if let Some(bytes) = bytes {
            stream.bytes(Some(bytes), now)
        } else {
            stream.demand(None, now)
        };
        self.sample.set(None);
        response
    }
}

#[cfg(feature = "js-glue")]
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Command {
    Demand,
    Bytes,
    End,
    Fail,
    Wake,
    Resume,
}

#[cfg(feature = "js-glue")]
impl Command {
    pub(crate) fn parse(code: Option<f64>) -> Option<Self> {
        match code? {
            0. => Some(Self::Demand),
            1. => Some(Self::Bytes),
            2. => Some(Self::End),
            3. => Some(Self::Fail),
            4. => Some(Self::Wake),
            5. => Some(Self::Resume),
            _ => None,
        }
    }
}

pub(crate) enum Packet {
    Read { body: u32, delay: Option<u32> },
    Chunk(Value),
    External,
}

pub(crate) fn encode_chunk(chunk: &Value) -> String {
    let kind = chunk.get("type").and_then(Value::as_str).unwrap_or_default();
    let mut packet = format!("{kind}\n");
    crate::js_json::write_value(chunk, &mut packet, crate::js_json::js_number);
    packet
}

struct Read {
    id: u32,
    timer: Option<(u32, f64)>,
}

pub(crate) struct Stream {
    pub task: BridgeTask,
    read: Option<Read>,
    output: Option<u32>,
    buffered: std::collections::VecDeque<Value>,
    pending: Option<Step>,
}

impl Stream {
    pub(crate) fn new(task: BridgeTask) -> Self {
        Self {
            task,
            read: None,
            output: None,
            buffered: std::collections::VecDeque::new(),
            pending: None,
        }
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn reading(&self) -> bool {
        self.read.is_some()
    }

    pub(crate) fn external(&mut self) -> Step {
        self.read = None;
        self.output = None;
        self.buffered.clear();
        self.pending.take().unwrap_or_else(|| self.task.poll())
    }

    pub(crate) fn demand(&mut self, first: Option<u32>, now: f64) -> Packet {
        if let Some(chunk) = self.buffered.pop_front() {
            return Packet::Chunk(chunk);
        }
        let Some(id) = self.output.take().or(first) else {
            return Packet::External;
        };
        self.task.complete_json(id, Value::Null);
        let step = self.task.poll();
        self.accept(step, now)
    }

    pub(crate) fn bytes(&mut self, bytes: Option<Vec<u8>>, now: f64) -> Packet {
        let Some(read) = self.read.take() else {
            return Packet::External;
        };
        self.task.complete_bytes(read.id, bytes);
        self.after_read(read, now)
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn fail(&mut self, error: Value, now: f64) -> Packet {
        let Some(read) = self.read.take() else {
            return Packet::External;
        };
        self.task.fail(read.id, error);
        self.after_read(read, now)
    }

    fn after_read(&mut self, read: Read, now: f64) -> Packet {
        let mut step = self.task.poll();
        if let Some((timer, _)) = read.timer {
            step.ops
                .retain(|op| op.id != timer || !matches!(op.effect, Effect::Abort(_)));
        }
        self.accept(step, now)
    }

    // A timer can have been armed several reads ago. Only the currently
    // outstanding read may time out. Idle time excludes a suspended consumer.
    pub(crate) fn wake(&mut self, now: f64) -> Option<f64> {
        let Some((id, deadline)) = self.read.as_ref().and_then(|read| read.timer) else {
            return Some(-1.);
        };
        if now < deadline {
            return Some((deadline - now).ceil());
        }
        self.read = None;
        self.task.complete_json(id, Value::Null);
        None
    }

    fn accept(&mut self, mut step: Step, now: f64) -> Packet {
        if step.done.is_none() {
            if let Some(packet) = self.grant(&step.ops, now) {
                return packet;
            }
            if let [op] = step.ops.as_mut_slice()
                && let Some(chunk) = self.emission(&mut op.effect)
            {
                self.output = Some(op.id);
                return Packet::Chunk(chunk);
            }
        }
        self.pending = Some(step);
        Packet::External
    }

    fn emission(&mut self, effect: &mut Effect) -> Option<Value> {
        // Usage and the finish reason must also reach the model accounting port.
        let private = |chunk: &Value| {
            matches!(
                chunk.get("type").and_then(Value::as_str),
                Some("text-delta" | "reasoning-delta" | "tool-call-delta" | "image-delta" | "block-start")
            )
        };
        match effect {
            Effect::Emit(value) if private(value) => Some(value.take()),
            Effect::EmitBatch(batch) if batch.iter().all(private) => {
                self.buffered = std::mem::take(batch).into();
                self.buffered.pop_front()
            }
            _ => None,
        }
    }

    fn grant(&mut self, ops: &[Op], now: f64) -> Option<Packet> {
        let (read, timer) = match ops {
            [read] => (read, None),
            [
                Op {
                    id,
                    effect: Effect::Sleep { ms },
                },
                read,
            ] => (read, Some((*id, u32::try_from(*ms).ok()?))),
            _ => return None,
        };
        let Effect::Read { body } = read.effect else {
            return None;
        };
        self.read = Some(Read {
            id: read.id,
            timer: timer.map(|(id, delay)| (id, now + f64::from(delay))),
        });
        Some(Packet::Read {
            body,
            delay: timer.map(|(_, delay)| delay),
        })
    }
}

#[cfg(all(test, feature = "wire-responses"))]
mod tests;
