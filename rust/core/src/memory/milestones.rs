//! Drain new ranges in submission order. Replay completed ranges from last to first.
use crate::io::{
    AbortSignal, Host,
    bridge::{PolicyResult, callback_error},
};
use serde_json::{Value, json};

use super::{budget::worth_compacting, optimizer_policy};

pub(super) struct Offer {
    pub text: String,
    pub cost: f64,
    pub turns: f64,
    pub rate: f64,
}

impl Offer {
    pub(super) fn summary(id: &str, summary: &str) -> String {
        format!("[Completed {id}: {summary}]")
    }
}

pub(super) trait Projector {
    type Error;
    type Targets;
    async fn select(&mut self, slot: usize) -> Result<Option<Self::Targets>, Self::Error>;
    async fn balanced(&self, targets: &Self::Targets) -> Result<bool, Self::Error>;
    async fn offer(&self) -> Result<Offer, Self::Error>;
    async fn stage(&mut self, text: String) -> Result<f64, Self::Error>;
    async fn enabled(&self) -> Result<bool, Self::Error>;
    async fn archive(&self) -> bool;
    async fn disposed(&self) -> Result<bool, Self::Error>;
    async fn check(&self) -> Result<(), Self::Error>;
    async fn skip(&self) -> Result<(), Self::Error>;
    async fn publish(&mut self, targets: Self::Targets) -> Result<(), Self::Error>;
    async fn count(&self) -> Result<usize, Self::Error>;
    async fn matches(&self, slot: usize) -> Result<bool, Self::Error>;
    async fn replace(&mut self, slot: usize) -> Result<(), Self::Error>;
    async fn invalidate(&self, slot: usize) -> Result<(), Self::Error>;
}

pub(super) async fn drain<P: Projector>(run: &mut P, count: usize) -> Result<(), P::Error> {
    for slot in 0..count {
        if !apply(run, slot).await? {
            break;
        }
    }
    for slot in (0..run.count().await?).rev() {
        if run.matches(slot).await? {
            run.replace(slot).await?;
        } else {
            run.invalidate(slot).await?;
        }
    }
    Ok(())
}

async fn apply<P: Projector>(run: &mut P, slot: usize) -> Result<bool, P::Error> {
    let Some(targets) = run.select(slot).await? else {
        run.skip().await?;
        return Ok(true);
    };
    if !run.balanced(&targets).await? || !beneficial(run).await? || !run.enabled().await? {
        run.skip().await?;
        return Ok(true);
    }
    let archived = run.archive().await;
    if run.disposed().await? {
        return Ok(false);
    }
    run.check().await?;
    if archived {
        run.publish(targets).await?;
    } else {
        run.skip().await?;
    }
    Ok(true)
}

async fn beneficial<P: Projector>(run: &mut P) -> Result<bool, P::Error> {
    let offer = run.offer().await?;
    let saved = run.stage(offer.text).await?;
    Ok(saved > 0.0 && worth_compacting(saved, offer.cost, offer.turns, offer.rate))
}

/// Project a JavaScript list through the same archive and invalidation sequence.
pub async fn project(host: &impl Host, count: usize) -> PolicyResult {
    let mut run = Projection {
        host,
        signal: AbortSignal::default(),
    };
    drain(&mut run, count).await?;
    Ok(Value::Null)
}

struct Projection<'a, H> {
    host: &'a H,
    signal: AbortSignal,
}

impl<H: Host> Projection<'_, H> {
    async fn call(&self, name: &str, data: Value) -> PolicyResult {
        self.host.call(name, data, &self.signal).await.map_err(callback_error)
    }
}

impl<H: Host> Projector for Projection<'_, H> {
    type Error = Value;
    type Targets = Value;

    async fn select(&mut self, slot: usize) -> Result<Option<Value>, Value> {
        let selection = self.call("selection", json!(slot)).await?;
        let targets = optimizer_policy::targets(&selection);
        Ok((!targets.is_null()).then_some(targets))
    }

    async fn balanced(&self, targets: &Value) -> Result<bool, Value> {
        Ok(self.call("balance", targets.clone()).await? == true)
    }

    async fn offer(&self) -> Result<Offer, Value> {
        let description = self.call("description", Value::Null).await?;
        let number = |key: &str| description.get(key).and_then(Value::as_f64);
        let text = |key: &str| description.get(key).and_then(Value::as_str).unwrap_or_default();
        Ok(Offer {
            text: Offer::summary(text("id"), text("summary")),
            rate: number("historyTokenCost").unwrap_or(1.0),
            cost: number("compactionCost").unwrap_or_default(),
            turns: number("remainingTurns").unwrap_or_default(),
        })
    }

    async fn stage(&mut self, text: String) -> Result<f64, Value> {
        Ok(self.call("stage", json!(text)).await?.as_f64().unwrap_or_default())
    }

    async fn enabled(&self) -> Result<bool, Value> {
        Ok(self.call("hasArchive", Value::Null).await? == true)
    }

    async fn archive(&self) -> bool {
        self.call("archive", Value::Null).await.is_ok()
    }

    async fn disposed(&self) -> Result<bool, Value> {
        Ok(self.call("disposed", Value::Null).await? == true)
    }

    async fn check(&self) -> Result<(), Value> {
        self.call("assertSignal", Value::Null).await.map(drop)
    }

    async fn skip(&self) -> Result<(), Value> {
        self.call("skipped", Value::Null).await.map(drop)
    }

    async fn publish(&mut self, targets: Value) -> Result<(), Value> {
        self.call("publish", targets).await.map(drop)
    }

    async fn count(&self) -> Result<usize, Value> {
        let count = self.call("completedCount", Value::Null).await?;
        Ok(count.as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or_default())
    }

    async fn matches(&self, slot: usize) -> Result<bool, Value> {
        Ok(self.call("matches", json!(slot)).await? == true)
    }

    async fn replace(&mut self, slot: usize) -> Result<(), Value> {
        self.call("replace", json!(slot)).await.map(drop)
    }

    async fn invalidate(&self, slot: usize) -> Result<(), Value> {
        self.call("invalidate", json!(slot)).await.map(drop)
    }
}

/// Validity is monotone. Stop reading at the first omitted or changed target.
#[derive(Default)]
pub(crate) struct Replay {
    invalid: bool,
}

impl Replay {
    pub(crate) fn visit<E>(&mut self, visible: bool, unchanged: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
        self.invalid = self.invalid || !visible || !unchanged()?;
        Ok(self.valid())
    }

    pub(crate) fn valid(&self) -> bool {
        !self.invalid
    }
}

/// Preserve the first target's position, even when a group is noncontiguous.
pub(crate) fn splice<C, I, E>(
    rows: &mut C,
    first: impl FnOnce(&C) -> Result<Option<I>, E>,
    omit: impl FnOnce(&mut C) -> Result<(), E>,
    insert: impl FnOnce(&mut C, I) -> Result<(), E>,
) -> Result<(), E> {
    if let Some(index) = first(rows)? {
        omit(rows)?;
        insert(rows, index)?;
    }
    Ok(())
}
