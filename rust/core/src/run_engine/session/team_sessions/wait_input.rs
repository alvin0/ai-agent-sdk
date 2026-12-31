//! Convert a model-issued wait to checked addresses and one bounded timer.
use crate::{leaf::constants::MAX_TIMER_MS, provider_http::policy::js_trim, team::validate_member_name};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
pub(super) enum Invalid {
    Object,
    UnknownField(&'static str),
    Targets,
    Duplicate,
    MissingName,
    Name(String),
    TimeoutType,
    TimeoutRange,
}

impl Invalid {
    pub(super) fn message(&self) -> &str {
        match self {
            Self::Object => "wait_agents arguments must be an object",
            Self::UnknownField(message) => message,
            Self::Targets => "wait_agents targets must be a non-empty array",
            Self::Duplicate => "wait_agents targets must be unique",
            Self::MissingName => "A2A member name must be a non-empty string",
            Self::Name(message) => message,
            Self::TimeoutType => "wait_agents timeoutMs must be a number",
            Self::TimeoutRange => "Timeout must be a bounded integer number of milliseconds",
        }
    }
}

pub(super) struct Input<'a> {
    pub(super) targets: Option<Vec<&'a str>>,
    pub(super) explicit_targets: bool,
    pub(super) timeout: Option<&'a Value>,
}

impl<'a> Input<'a> {
    pub(super) fn parse(value: &'a Value, compatibility: bool) -> Result<Self, Invalid> {
        let (alias, refusal) = if compatibility {
            ("timeoutMs", "wait_agents arguments contain unknown fields")
        } else {
            ("timeout_ms", "unknown wait_agents field")
        };
        let fields = value.as_object().ok_or(Invalid::Object)?;
        if fields
            .keys()
            .any(|field| !matches!(field.as_str(), "targets" | "timeoutMs") && field != alias)
        {
            return Err(Invalid::UnknownField(refusal));
        }
        let targets = fields
            .get("targets")
            .filter(|value| !value.is_null())
            .map(targets)
            .transpose()?;
        let timeout = fields
            .get("timeout_ms")
            .filter(|value| !value.is_null())
            .or_else(|| fields.get("timeoutMs"));
        Ok(Self {
            targets,
            explicit_targets: fields.contains_key("targets"),
            timeout,
        })
    }

    pub(super) fn budget(&self, minimum: f64, maximum: Option<f64>) -> Result<Option<f64>, Invalid> {
        Ok(match self.timeout.map(duration).transpose()? {
            None => maximum,
            Some(request) => {
                let budget = request.max(minimum);
                Some(maximum.map_or(budget, |limit| budget.min(limit)))
            }
        })
    }
}

fn targets(raw: &Value) -> Result<Vec<&str>, Invalid> {
    let list = raw.as_array().filter(|list| !list.is_empty()).ok_or(Invalid::Targets)?;
    let mut seen = BTreeSet::new();
    list.iter()
        .map(|value| {
            let name = value
                .as_str()
                .filter(|name| !js_trim(name).is_empty())
                .ok_or(Invalid::MissingName)?;
            validate_member_name(name, "A2A member name").map_err(|error| Invalid::Name(error.message))?;
            if !seen.insert(name) {
                return Err(Invalid::Duplicate);
            }
            Ok(name)
        })
        .collect()
}

fn duration(value: &Value) -> Result<f64, Invalid> {
    let number = value.as_f64().ok_or(Invalid::TimeoutType)?;
    if !(1.0..=f64::from(MAX_TIMER_MS)).contains(&number) || number.fract() != 0.0 {
        return Err(Invalid::TimeoutRange);
    }
    Ok(number)
}

#[cfg(test)]
mod tests {
    use super::{Input, Invalid};
    use serde_json::json;

    #[test]
    fn timeout_alias_prefers_snake_case_and_obeys_limits() -> Result<(), Invalid> {
        let value = json!({"targets":["two","one"],"timeout_ms":200,"timeoutMs":400});
        let request = Input::parse(&value, false)?;
        assert_eq!(request.targets, Some(vec!["two", "one"]));
        assert_eq!(request.budget(300.0, None)?, Some(300.0));
        assert_eq!(request.budget(300.0, Some(250.0))?, Some(250.0));
        Ok(())
    }

    #[test]
    fn rejects_explicit_empty_and_duplicate_targets() {
        assert!(matches!(
            Input::parse(&json!({"targets":[]}), true),
            Err(Invalid::Targets)
        ));
        assert!(matches!(
            Input::parse(&json!({"targets":["one","one"]}), false),
            Err(Invalid::Duplicate)
        ));
        assert!(matches!(
            Input::parse(&json!({"timeoutMs":2.5}), false).and_then(|request| request.budget(300.0, None)),
            Err(Invalid::TimeoutRange)
        ));
    }
}
