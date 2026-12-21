use super::{AbortSignal, EmbeddingCall, Host, Value, call, decode};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Prepared {
    #[serde(flatten)]
    pub config: EmbeddingCall,
    #[serde(default)]
    pub cache: bool,
    #[serde(default)]
    pub cache_summary: bool,
    #[serde(default)]
    pub vector_runs: bool,
    #[serde(default)]
    pub configure: bool,
    #[serde(default)]
    pub default_estimator: bool,
    #[serde(default)]
    pub default_measurement_bytes: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Limits {
    pub max_items: Option<f64>,
    pub max_tokens: Option<f64>,
    pub max_bytes: Option<f64>,
    #[serde(default)]
    pub default_estimator: bool,
    #[serde(default)]
    pub default_measurement_bytes: bool,
}

use crate::run_engine::host_executor::{HostAction, HostOperation};

// This operation owns the call from preparation through cache partition and
// configuration. Only indexes travel through the standalone callback port.
#[derive(Default)]
enum Setup {
    #[default]
    New,
    Preparing,
    Reading {
        prepared: Prepared,
        pending: Vec<u32>,
        index: u32,
    },
    Publishing(Prepared),
    Configuring(Prepared),
    Done,
}

enum Request {
    Prepare,
    Read(u32),
    Publish(Value),
    Configure,
}

impl Setup {
    fn configure(&mut self, prepared: Prepared) -> HostAction<Request, Prepared, Value> {
        if prepared.configure {
            *self = Self::Configuring(prepared);
            HostAction::Effect(Request::Configure)
        } else {
            HostAction::Finish(prepared)
        }
    }

    fn read(&mut self, mut prepared: Prepared, pending: Vec<u32>, index: u32) -> HostAction<Request, Prepared, Value> {
        if index < prepared.config.input_count {
            *self = Self::Reading {
                prepared,
                pending,
                index,
            };
            HostAction::Effect(Request::Read(index))
        } else {
            let input = &mut prepared.config;
            input.pending_count = input
                .input_count
                .saturating_sub(u32::try_from(input.cached_indexes.len()).unwrap_or(input.input_count));
            let payload = if prepared.cache_summary {
                json!({"indexes": pending, "hits": input.cached_indexes.len()})
            } else {
                json!(pending)
            };
            *self = Self::Publishing(prepared);
            HostAction::Effect(Request::Publish(payload))
        }
    }
}

impl HostOperation for Setup {
    type Effect = Request;
    type Receipt = Result<Value, Value>;
    type Output = Prepared;
    type Error = Value;

    fn resume(&mut self, receipt: Self::Receipt) -> HostAction<Request, Prepared, Value> {
        use HostAction::{Effect, Throw};
        let previous = std::mem::replace(self, Self::Done);
        let value = match receipt {
            Ok(value) => value,
            Err(error) => return Throw(error),
        };
        match previous {
            Self::New => {
                *self = Self::Preparing;
                Effect(Request::Prepare)
            }
            Self::Preparing => match decode::<Prepared>(value) {
                Ok(prepared) if prepared.cache => self.read(prepared, Vec::new(), 0),
                Ok(prepared) => self.configure(prepared),
                Err(error) => Throw(error),
            },
            Self::Reading {
                mut prepared,
                mut pending,
                index,
            } => {
                match decode(value) {
                    Ok(true) => prepared.config.cached_indexes.push(index),
                    Ok(false) => pending.push(index),
                    Err(error) => return Throw(error),
                }
                self.read(prepared, pending, index + 1)
            }
            Self::Publishing(prepared) => self.configure(prepared),
            Self::Configuring(mut prepared) => {
                let limits = match decode::<Limits>(value) {
                    Ok(limits) => limits,
                    Err(error) => return Throw(error),
                };
                prepared.config.max_items = limits.max_items;
                prepared.config.max_tokens = limits.max_tokens;
                prepared.config.max_bytes = limits.max_bytes;
                prepared.default_estimator = limits.default_estimator;
                prepared.default_measurement_bytes = limits.default_measurement_bytes;
                HostAction::Finish(prepared)
            }
            Self::Done => Throw(super::fault("embedding setup already settled")),
        }
    }
}

pub(super) async fn prepare(host: &impl Host) -> Result<Prepared, Value> {
    let mut setup = Setup::default();
    let signal = AbortSignal::default();
    let mut receipt = Ok(Value::Null);
    loop {
        let (name, payload) = match setup.resume(receipt) {
            HostAction::Effect(Request::Prepare) => ("prepare", Value::Null),
            HostAction::Effect(Request::Read(index)) => ("cacheRead", json!(index)),
            HostAction::Effect(Request::Publish(pending)) => ("partition", pending),
            HostAction::Effect(Request::Configure) => ("configure", Value::Null),
            HostAction::Finish(prepared) => return Ok(prepared),
            HostAction::Throw(error) => return Err(error),
        };
        receipt = call(host, name, payload, &signal).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HostAction::{Effect, Finish, Throw};

    fn begin() -> Setup {
        let mut setup = Setup::default();
        assert!(matches!(setup.resume(Ok(Value::Null)), Effect(Request::Prepare)));
        setup
    }

    fn inputs(cache: bool, configure: bool) -> Value {
        json!({
            "inputCount": 2, "pendingCount": 2, "concurrency": 1,
            "cachedIndexes": [], "cache": cache, "configure": configure
        })
    }

    #[test]
    fn configure_follows_partition_and_preserves_cache_order() {
        let mut setup = begin();
        assert!(matches!(setup.resume(Ok(inputs(true, true))), Effect(Request::Read(0))));
        assert!(matches!(setup.resume(Ok(json!(true))), Effect(Request::Read(1))));
        assert!(matches!(setup.resume(Ok(json!(false))), Effect(Request::Publish(rows)) if rows == json!([1])));
        assert!(matches!(setup.resume(Ok(Value::Null)), Effect(Request::Configure)));
        assert!(matches!(setup.resume(Ok(json!({"maxItems": 7}))), Finish(p)
            if p.config.cached_indexes == [0] && p.config.pending_count == 1 && p.config.max_items == Some(7.0)));
        assert!(matches!(setup.resume(Ok(Value::Null)), Throw(_)));
    }

    #[test]
    fn uncached_prepared_data_has_no_extra_round_trip() {
        let mut setup = begin();
        assert!(matches!(setup.resume(Ok(inputs(false, false))), Finish(p) if p.config.pending_count == 2));
    }

    #[test]
    fn wire_projection_reuses_the_partition_ticket_for_hit_counts() {
        let mut setup = begin();
        let mut args = inputs(true, false);
        if let Some(fields) = args.as_object_mut() {
            fields.insert("cacheSummary".into(), Value::Bool(true));
        }
        setup.resume(Ok(args));
        setup.resume(Ok(json!(false)));
        assert!(matches!(setup.resume(Ok(json!(true))), Effect(Request::Publish(rows))
            if rows == json!({"indexes":[0],"hits":1})));
        assert!(matches!(setup.resume(Ok(Value::Null)), Finish(p)
            if p.config.cached_indexes == [1] && p.config.pending_count == 1));
    }

    #[test]
    fn failed_read_skips_remaining_reads_and_configuration() {
        let mut setup = begin();
        setup.resume(Ok(inputs(true, true)));
        let failure = json!({"handle": 3});
        assert!(matches!(setup.resume(Err(failure.clone())), Throw(error) if error == failure));
        assert!(matches!(setup.resume(Ok(json!(false))), Throw(_)));
    }
}
