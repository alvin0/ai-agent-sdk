//! Forward the handles for a compaction of a member or the public session.
use super::{Js, JsResult};

#[derive(Clone)]
struct Host<J: Js> {
    j: J,
    api: J::Value,
    owner: J::Value,
    engine: J::Value,
    invocation: J::Value,
    memo: J::Value,
}
impl<J: Js> Host<J> {
    fn call(&self, k: &'static str, a: &[J::Value]) -> JsResult<J> {
        let j = self.j;
        j.invoke(&j.get_static(&self.api, k)?, &j.undefined(), a)
    }
}

/// One session's compaction, called by the session flow with its own host table.
pub(in crate::js_glue) struct Compaction<J: Js> {
    pub api: J::Value,
    pub owner: J::Value,
    pub engine: J::Value,
    pub invocation: J::Value,
    pub policy: J::Value,
    /// An object of the session. It keeps what the session learned about its models.
    pub memo: J::Value,
}
impl<J: Js> Compaction<J> {
    fn host(self, j: J) -> (Host<J>, J::Value) {
        let host = Host {
            j,
            api: self.api,
            owner: self.owner,
            engine: self.engine,
            invocation: self.invocation,
            memo: self.memo,
        };
        (host, self.policy)
    }
    /// Compact inside a run, under its signal and lifecycle.
    pub fn maintain(self, j: J, parent: J::Value, delivery: J::Value) -> JsResult<J> {
        let (host, policy) = self.host(j);
        host.run(policy, parent, delivery)
    }
    /// Transfer the live handles to the application before opening the summary.
    pub fn manual(self, j: J, tools: J::Value, context: J::Value) -> JsResult<J> {
        let (host, policy) = self.host(j);
        let packet = j.record_static(&[
            ("owner", host.owner.clone()),
            ("engine", host.engine.clone()),
            ("memo", host.memo.clone()),
            ("invocation", host.invocation.clone()),
            ("policy", policy),
            ("tools", tools),
            ("parent", j.get_static(&context, "signal")?),
            ("configuration", j.get_static(&context, "configuration")?),
            ("refused", j.get_static(&context, "refused")?),
            ("lifecycle", j.get_static(&context, "lifecycle")?),
        ])?;
        host.call("manualCompaction", &[packet])
    }
}

impl<J: Js> Host<J> {
    fn run(self, policy: J::Value, parent: J::Value, delivery: J::Value) -> JsResult<J> {
        let packet = self.j.record_static(&[
            ("owner", self.owner.clone()),
            ("engine", self.engine.clone()),
            ("memo", self.memo.clone()),
            ("invocation", self.invocation.clone()),
            ("policy", policy),
            ("parent", parent),
            ("delivery", delivery),
        ])?;
        self.call("runCompaction", &[packet])
    }
}
