//! Normalize host observations at the point of admission. The adapter reports
//! which user capability failed, without constructing a public SDK error.
use super::{Mode, ToolFailure};
use serde::{Deserialize, Deserializer};

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(in crate::run_engine) enum Failure {
    Reported { code: String, message: String },
    Missing { missing: String },
    Decode { decode: String },
    Parse { parse: String },
}

impl From<Failure> for ToolFailure {
    fn from(failure: Failure) -> Self {
        let (code, message) = match failure {
            Failure::Reported { code, message } => {
                return Self {
                    code,
                    message,
                    extra: Default::default(),
                };
            }
            Failure::Missing { missing } => ("UNKNOWN_TOOL", format!("no tool named \"{missing}\" is available")),
            Failure::Decode { decode } => (
                "MALFORMED_ARGUMENTS",
                format!("arguments were not valid JSON: {decode}"),
            ),
            Failure::Parse { parse } => ("INVALID_ARGUMENTS", format!("invalid arguments: {parse}")),
        };
        Self {
            extra: Default::default(),
            code: code.into(),
            message,
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Concurrency {
    Safe(bool),
    Catalog(Mode),
}

pub(super) fn mode<'de, D: Deserializer<'de>>(decoder: D) -> Result<Mode, D::Error> {
    Ok(match Concurrency::deserialize(decoder)? {
        Concurrency::Safe(true) => Mode::Parallel,
        Concurrency::Safe(false) => Mode::Exclusive,
        Concurrency::Catalog(mode) => mode,
    })
}

#[cfg(test)]
mod tests {
    use super::{Mode, ToolFailure};
    use crate::run_engine::protocol::ToolPreparation;
    use serde_json::{from_value, json};

    #[test]
    fn admits_exactly_one_failure_cause() -> serde_json::Result<()> {
        for (packet, code, message) in [
            (
                json!({"missing":"lookup"}),
                "UNKNOWN_TOOL",
                "no tool named \"lookup\" is available",
            ),
            (
                json!({"decode":"bad"}),
                "MALFORMED_ARGUMENTS",
                "arguments were not valid JSON: bad",
            ),
            (json!({"parse":"bad"}), "INVALID_ARGUMENTS", "invalid arguments: bad"),
            (json!({"code":"APP","message":"bad"}), "APP", "bad"),
        ] {
            let error: ToolFailure = from_value(packet)?;
            assert_eq!((error.code.as_str(), error.message.as_str()), (code, message));
        }
        for packet in [
            json!({"decode":"x","parse":"y"}),
            json!({"code":"APP"}),
            json!({"missing":false}),
        ] {
            assert!(from_value::<ToolFailure>(packet).is_err());
        }
        Ok(())
    }

    #[test]
    fn callback_and_catalog_concurrency_agree() -> serde_json::Result<()> {
        for (safe, label, expected) in [
            (true, "parallel", Mode::Parallel),
            (false, "exclusive", Mode::Exclusive),
        ] {
            for fact in [json!(safe), json!(label)] {
                let value = from_value::<ToolPreparation>(json!({"kind":"ready","args":0,"mode":fact}))?;
                assert!(matches!(value, ToolPreparation::Ready {mode,..} if mode==expected));
            }
        }
        assert!(from_value::<ToolPreparation>(json!({"kind":"ready","args":0,"mode":1})).is_err());
        Ok(())
    }
}
