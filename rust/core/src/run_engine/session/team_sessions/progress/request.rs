//! Validate the public progress tool's argument surface before changing a schedule.
use serde_json::Value;

pub(in super::super) enum Request<'a> {
    Stop,
    Schedule {
        interval_ms: f64,
        worker_names: Option<Vec<&'a str>>,
    },
}

pub(in super::super) enum Invalid {
    Object,
    Stop,
    Interval,
    Targets,
}

impl Invalid {
    pub(in super::super) const fn message(self) -> &'static str {
        match self {
            Self::Object => "progress_updates arguments must be an object",
            Self::Stop => "stop must be boolean",
            Self::Interval => "interval_ms must be a positive safe integer",
            Self::Targets => "targets must be a nonempty array of worker names",
        }
    }
}

impl<'a> Request<'a> {
    pub(in super::super) fn parse(value: &'a Value) -> Result<Self, Invalid> {
        let object = value.as_object().ok_or(Invalid::Object)?;
        match object.get("stop") {
            Some(Value::Bool(true)) => return Ok(Self::Stop),
            Some(Value::Bool(false)) | None => {}
            Some(_) => return Err(Invalid::Stop),
        }
        let interval_ms = object
            .get("interval_ms")
            .and_then(Value::as_f64)
            .filter(|&interval| crate::tool::definition::positive_safe_integer(interval))
            .ok_or(Invalid::Interval)?;
        let worker_names = object.get("targets").map(parse_names).transpose()?;
        Ok(Self::Schedule {
            interval_ms,
            worker_names,
        })
    }
}

fn parse_names(value: &Value) -> Result<Vec<&str>, Invalid> {
    let entries = value
        .as_array()
        .filter(|entries| !entries.is_empty())
        .ok_or(Invalid::Targets)?;
    entries
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .filter(|name| !crate::provider_http::policy::js_trim(name).is_empty())
                .ok_or(Invalid::Targets)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Invalid, Request};
    use serde_json::json;

    #[test]
    fn stop_is_independent_of_schedule_validation() {
        assert!(matches!(
            Request::parse(&json!({"stop":true,"interval_ms":"bad"})),
            Ok(Request::Stop)
        ));
        assert!(matches!(Request::parse(&json!({"stop":null})), Err(Invalid::Stop)));
        assert!(matches!(
            Request::parse(&json!({"interval_ms":9_007_199_254_740_992_u64})),
            Err(Invalid::Interval)
        ));
        assert!(matches!(
            Request::parse(&json!({"interval_ms":1000,"targets":[" "]})),
            Err(Invalid::Targets)
        ));
        assert!(matches!(
            Request::parse(&json!({"interval_ms":1000.0})),
            Ok(Request::Schedule { .. })
        ));
        assert!(matches!(
            Request::parse(&json!({"interval_ms":9_007_199_254_740_991_u64,"targets":["a","b","a"]})),
            Ok(Request::Schedule { interval_ms, worker_names: Some(names) })
                if interval_ms == 9_007_199_254_740_991.0 && names == ["a", "b", "a"]
        ));
    }
}
