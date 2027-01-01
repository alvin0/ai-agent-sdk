//! One local inbox. Only admission, the member run and terminal delivery require a host wait.
use crate::io::{AbortSignal, Host, Value, bridge::callback_error};
use serde_json::json;

/// Recheck admission at the idle boundary. A direct turn may have covered the pending messages.
pub(crate) enum Admission {
    Held,
    Covered,
    Start,
}

impl Admission {
    pub(crate) fn resolve(held: bool, covered: bool) -> Self {
        if held {
            Self::Held
        } else if covered {
            Self::Covered
        } else {
            Self::Start
        }
    }
}

/// A successful response that arrived after cancellation does not clear a previous error.
/// A cancelled failure has no new diagnostic and clears the stale one.
pub(crate) struct Cancellation {
    pub(crate) clear_error: bool,
}

impl Cancellation {
    pub(crate) fn resolve(stopped: bool, failed: bool) -> Option<Self> {
        stopped.then_some(Self { clear_error: failed })
    }
}

pub(crate) trait Port {
    type Error;
    type Mark: Clone;

    fn cancelled(&self) -> Result<bool, Self::Error>;
    async fn pending(&self) -> Result<bool, Self::Error>;
    async fn wait_start(&self) -> Result<bool, Self::Error>;
    async fn wait_idle(&self) -> Result<(), Self::Error>;
    async fn held(&self) -> Result<bool, Self::Error>;
    async fn requested(&self) -> Result<Self::Mark, Self::Error>;
    async fn answered(&self) -> Result<bool, Self::Error>;
    async fn covered(&self, through: Self::Mark) -> Result<(), Self::Error>;
    async fn start(&self) -> Result<(), Self::Error>;
    async fn run(&self) -> Result<(), Self::Error>;
    async fn running(&self) -> Result<bool, Self::Error>;
    async fn record(&self, through: Self::Mark) -> Result<bool, Self::Error>;
    async fn emit(&self, failed: bool) -> Result<(), Self::Error>;
    async fn terminal(&self) -> Result<(), Self::Error>;
    async fn failed(&self, through: Self::Mark, error: Self::Error) -> Result<(), Self::Error>;
    async fn cancel(&self, through: Self::Mark, clear: bool) -> Result<(), Self::Error>;
    async fn remaining(&self, reported: bool) -> Result<(), Self::Error>;
}

pub(crate) async fn drive<P: Port>(port: &P) -> Result<(), P::Error> {
    let mut reported = false;
    while port.pending().await? {
        if port.cancelled()? {
            return port.remaining(reported).await;
        }
        match advance(port).await {
            Ok(cancelled) => reported |= cancelled,
            Err(_) if port.cancelled()? => return port.remaining(reported).await,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

async fn advance<P: Port>(port: &P) -> Result<bool, P::Error> {
    while port.wait_start().await? {}
    port.wait_idle().await?;
    let held = port.held().await?;
    let through = port.requested().await?;
    match Admission::resolve(held, !held && port.answered().await?) {
        Admission::Held => return Ok(false),
        Admission::Covered => {
            port.covered(through).await?;
            return Ok(false);
        }
        Admission::Start => {}
    }
    port.start().await?;
    wake_once(port, through).await
}

async fn wake_once<P: Port>(port: &P, through: P::Mark) -> Result<bool, P::Error> {
    let result = port.run().await;
    if let Some(cancel) = Cancellation::resolve(port.cancelled()?, result.is_err()) {
        port.cancel(through, cancel.clear_error).await?;
        return Ok(true);
    }
    let result = match result {
        Ok(()) => publish(port, through.clone()).await,
        Err(error) => Err(error),
    };
    if let Err(error) = result {
        if let Some(cancel) = Cancellation::resolve(port.cancelled()?, true) {
            port.cancel(through, cancel.clear_error).await?;
            return Ok(true);
        }
        if !port.running().await? {
            port.failed(through, error).await?;
        }
    }
    Ok(false)
}

async fn publish<P: Port>(port: &P, through: P::Mark) -> Result<(), P::Error> {
    let failed = port.record(through).await?;
    port.emit(failed).await?;
    port.terminal().await
}

/// Drive a callback host. The caller signal cancels the current generation, including pending starts.
pub async fn run(host: &impl Host, caller: &AbortSignal) -> Result<Value, Value> {
    let port = Callbacks {
        host,
        caller,
        effects: AbortSignal::default(),
    };
    drive(&port).await?;
    Ok(Value::Null)
}

struct Callbacks<'a, H> {
    host: &'a H,
    caller: &'a AbortSignal,
    effects: AbortSignal,
}

impl<H: Host> Callbacks<'_, H> {
    async fn call(&self, key: &str, arg: Value) -> Result<Value, Value> {
        self.host.call(key, arg, &self.effects).await.map_err(callback_error)
    }

    async fn fact(&self, key: &str) -> Result<bool, Value> {
        Ok(self.call(key, Value::Null).await?.as_bool().unwrap_or(false))
    }
}

impl<H: Host> Port for Callbacks<'_, H> {
    type Error = Value;
    type Mark = Value;

    fn cancelled(&self) -> Result<bool, Value> {
        Ok(self.caller.is_aborted())
    }
    async fn pending(&self) -> Result<bool, Value> {
        self.fact("pending").await
    }
    async fn wait_start(&self) -> Result<bool, Value> {
        self.fact("waitForStart").await
    }
    async fn wait_idle(&self) -> Result<(), Value> {
        self.call("waitForIdle", Value::Null).await.map(drop)
    }
    async fn held(&self) -> Result<bool, Value> {
        self.fact("held").await
    }
    async fn requested(&self) -> Result<Value, Value> {
        self.call("requested", Value::Null).await
    }
    async fn answered(&self) -> Result<bool, Value> {
        self.fact("answered").await
    }
    async fn covered(&self, through: Value) -> Result<(), Value> {
        self.call("recordAnswered", through).await.map(drop)
    }
    async fn start(&self) -> Result<(), Value> {
        self.call("emitStart", Value::Null).await.map(drop)
    }
    async fn run(&self) -> Result<(), Value> {
        self.call("runPending", Value::Null).await.map(drop)
    }
    async fn running(&self) -> Result<bool, Value> {
        self.fact("running").await
    }
    async fn record(&self, through: Value) -> Result<bool, Value> {
        Ok(self.call("recordResponse", through).await?.as_bool().unwrap_or(false))
    }
    async fn emit(&self, failed: bool) -> Result<(), Value> {
        self.call(if failed { "emitError" } else { "emitEnd" }, Value::Null)
            .await
            .map(drop)
    }
    async fn terminal(&self) -> Result<(), Value> {
        self.call("publishTerminal", Value::Null).await.map(drop)
    }
    async fn failed(&self, through: Value, error: Value) -> Result<(), Value> {
        self.call("recordError", json!({"through":through,"error":error}))
            .await
            .map(drop)
    }
    async fn cancel(&self, through: Value, clear: bool) -> Result<(), Value> {
        self.call("cancelOne", json!({"through":through,"clearError":clear}))
            .await
            .map(drop)
    }
    async fn remaining(&self, reported: bool) -> Result<(), Value> {
        self.call("cancelRemaining", json!(reported)).await.map(drop)
    }
}
