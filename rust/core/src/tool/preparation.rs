//! Compile the finite preparation protocol once per host runtime. The host owns
//! raw argument materialization, user callbacks and the returned object graph.
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Mode {
    Exclusive,
}

#[derive(Serialize)]
struct Failure {
    code: &'static str,
    prefix: &'static str,
    suffix: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Plan {
    missing: Failure,
    malformed: Failure,
    invalid: Failure,
    display: &'static str,
    fallback: &'static str,
    is_error: bool,
    content_type: &'static str,
    blocked: Mode,
    unclassified: Mode,
    classifier_failed: Mode,
}

fn compile() -> Plan {
    Plan {
        missing: Failure {
            code: "UNKNOWN_TOOL",
            prefix: "no tool named \"",
            suffix: "\" is available",
        },
        malformed: Failure {
            code: "MALFORMED_ARGUMENTS",
            prefix: "",
            suffix: "",
        },
        invalid: Failure {
            code: "INVALID_ARGUMENTS",
            prefix: "invalid arguments: ",
            suffix: "",
        },
        display: "Error: ",
        fallback: "the tool failed without a message",
        is_error: true,
        content_type: "text",
        blocked: Mode::Exclusive,
        unclassified: Mode::Exclusive,
        classifier_failed: Mode::Exclusive,
    }
}

pub(super) fn packet() -> serde_json::Value {
    serde_json::json!(compile())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn templates_match_the_shared_error_contract() {
        let plan = compile();
        for template in [plan.missing, plan.malformed, plan.invalid] {
            let message = format!("{}detail{}", template.prefix, template.suffix);
            let error = crate::tool::result::failure(&json!(message), &json!(template.code));
            assert_eq!(
                error,
                json!({
                    "error":{"message":message,"code":template.code},
                    "isError":true,"content":[{"type":"text","text":format!("{}{message}",plan.display)}]
                })
            );
        }
        assert_eq!(plan.blocked, Mode::Exclusive);
        assert_eq!(plan.classifier_failed, Mode::Exclusive);
    }
}
