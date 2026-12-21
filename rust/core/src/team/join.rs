//! Drain managed team work, then wake the lead only while synthesis is owed.

use crate::io::{
    AbortSignal, Host, Value,
    bridge::{BridgeTask, SyncEffects, callback_error},
};

struct Join<'a, H> {
    host: &'a H,
    signal: AbortSignal,
}

impl<H: Host> Join<'_, H> {
    async fn call(&self, name: &str, input: Value) -> Result<Value, Value> {
        self.host.call(name, input, &self.signal).await.map_err(callback_error)
    }

    async fn step(&self, name: &str) -> Result<(), Value> {
        self.call(name, Value::Null).await.map(|_| ())
    }

    async fn fact(&self, name: &str) -> Result<bool, Value> {
        self.call(name, Value::Null).await.map(|value| value == true)
    }

    async fn drain(&self) -> Result<(), Value> {
        let outstanding = self.call("outstanding", Value::Null).await?;
        if self.fact("synthesis").await? {
            self.step("joinCollaboration").await?;
        }
        self.step("joinMembers").await?;
        self.step("joinClosing").await?;
        self.step("awaitLead").await?;
        if self.fact("reports").await? {
            self.step("deferReports").await?;
        }
        self.step("flushReports").await?;
        self.step("awaitLead").await?;
        self.call("observeSynthesis", outstanding).await?;
        Ok(())
    }

    async fn finish_cycle(&self) -> Result<bool, Value> {
        for name in ["preparing", "inputs", "workers", "reports"] {
            if self.fact(name).await? {
                return Ok(false);
            }
        }
        if !self.fact("synthesis").await? {
            return Ok(true);
        }
        if self.fact("exhausted").await? {
            self.step("synthesisExhausted").await?;
            return Ok(true);
        }
        self.call("wakeLead", Value::from("All workers settled — synthesize now."))
            .await?;
        Ok(false)
    }
}

pub async fn run(host: &impl Host, caller: &AbortSignal) -> Result<Value, Value> {
    let join = Join {
        host,
        signal: AbortSignal::default(),
    };
    loop {
        if let Some(reason) = caller.reason() {
            return Err(reason);
        }
        join.drain().await?;
        if join.finish_cycle().await? {
            return Ok(Value::Null);
        }
    }
}

pub fn task(sync: SyncEffects) -> BridgeTask {
    BridgeTask::new(sync, |host, caller| async move { run(&host, &caller).await })
}
