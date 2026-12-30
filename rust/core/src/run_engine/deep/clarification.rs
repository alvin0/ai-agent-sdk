//! A model tool can suspend on a bounded request addressed by its call ID.
use crate::{
    mode::user_input,
    provider_http::policy::js_trim,
    run_engine::{ToolCall, arguments, protocol::ToolFailure, thrown::Thrown},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(in crate::run_engine) const ASK: &str = crate::agent_mode::control_names::REQUEST_USER_INPUT;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct Policy {
    pub(in crate::run_engine) timeout_ms: Option<u32>,
}

impl Policy {
    pub(in crate::run_engine) fn valid(self) -> bool {
        self.timeout_ms.is_none_or(|ms| (1..=2_147_483_647).contains(&ms))
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Abort {
    Abort,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum PublicResponse {
    Answered(Value),
    Abort(Abort),
}

pub mod answers;
pub(in crate::run_engine) const PARAMETERS: &str = include_str!("../../mode/user_input_schema.json");
pub(in crate::run_engine) fn description(interactive: bool) -> &'static str {
    if interactive {
        concat!(
            "Ask the user one to three short questions when a material choice or missing fact requires human input, ",
            "then wait for the response. Provide 2-3 mutually exclusive suggestions; ",
            "free-form input is added by the client."
        )
    } else {
        concat!(
            "Ask the user one to three short clarification questions only when blocked, then wait for the response. ",
            "Provide suggested choices; free-form input is added by the client."
        )
    }
}

/// Read the immutable schema through an explicit carrier entry once per mode.
pub fn tool_schema(interactive: bool) -> Result<String, crate::run_engine::WireFault> {
    let description = description(interactive);
    let parameters: &serde_json::value::RawValue =
        serde_json::from_str(PARAMETERS).map_err(crate::run_engine::WireFault::Input)?;
    #[derive(Serialize)]
    struct Schema<'a> {
        name: &'static str,
        description: &'static str,
        parameters: &'a serde_json::value::RawValue,
    }
    crate::run_engine::wire::encode(&Schema {
        name: ASK,
        description,
        parameters,
    })
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
/// Correlates an open question with its answer.
pub struct RequestId(String);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
/// A blocking question batch from the model.
pub struct Request {
    /// Stable identifier supplied to the application.
    pub request_id: RequestId,
    /// ID of the question tool call.
    pub call_id: RequestId,
    /// One-based turn number.
    pub turn: u32,
    /// Step inside the turn.
    pub step: u32,
    /// Questions in model order.
    pub questions: Vec<Question>,
    /// Whether the turn waits for this reply.
    pub is_blocking: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
/// One question with its suggested replies.
pub struct Question {
    /// Key for the corresponding answer.
    pub id: String,
    /// Brief title.
    pub header: String,
    /// Text of this question.
    pub question: String,
    /// Suggested choices.
    pub options: Vec<Choice>,
    /// Whether the client accepts text in addition to suggestions.
    pub allow_free_form: bool,
}

#[derive(Clone, Debug, Serialize)]
/// One suggested reply.
pub struct Choice {
    /// Suggested answer text.
    pub label: String,
    /// Explanation of the option.
    pub description: String,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Answer {
    Answered {
        request_id: RequestId,
        /// JSON drops an answer that is undefined.
        #[serde(default)]
        response: Value,
    },
    Unanswered {
        request_id: RequestId,
    },
    Aborted {
        request_id: RequestId,
    },
    /// The value that the broker threw.
    Failed {
        request_id: RequestId,
        thrown: Thrown,
    },
}

pub(in crate::run_engine) enum Settlement {
    Answered { response: Value, result: Value },
    Unanswered { result: Value },
    Aborted,
    Failed(Thrown),
}

#[derive(Debug)]
pub(in crate::run_engine) enum Fault {
    WrongRequest,
    InvalidAnswer { response: Value, message: String },
}

impl Request {
    pub(super) fn questions(&self) -> &impl Serialize {
        &self.questions
    }

    /// The call and how many questions it asks.
    pub(in crate::run_engine) fn observation_identity(&self) -> (&str, usize) {
        (&self.call_id.0, self.questions.len())
    }

    pub(in crate::run_engine) fn admit(call: &ToolCall, (turn, step): (u32, u32)) -> Result<Self, ToolFailure> {
        let input = arguments::read(&call.raw_arguments)?;
        Self::from_args(call.call_id.clone(), (turn, step), &input).map_err(|message| ToolFailure {
            extra: Default::default(),
            code: "INVALID_ARGUMENTS".into(),
            message: format!("invalid arguments: {message}"),
        })
    }

    pub(in crate::run_engine) fn from_args(
        call_id: String,
        (turn, step): (u32, u32),
        input: &Value,
    ) -> Result<Self, String> {
        if !input.is_object() {
            return Err("request_user_input arguments must be an object".into());
        }
        let rows = input
            .get("questions")
            .and_then(Value::as_array)
            .filter(|rows| (1..=3).contains(&rows.len()))
            .ok_or("questions must contain one to three items")?;
        let mut ids = HashSet::new();
        let questions = rows
            .iter()
            .enumerate()
            .map(|(index, value)| Question::admit(value, index, &mut ids))
            .collect::<Result<_, _>>()?;
        let call_id = RequestId(call_id);
        Ok(Self {
            request_id: call_id.clone(),
            call_id,
            turn,
            step,
            questions,
            is_blocking: true,
        })
    }

    pub(in crate::run_engine) fn receive(&self, answer: Answer, deadline_ms: Option<u32>) -> Result<Settlement, Fault> {
        if answer.id() != &self.request_id {
            return Err(Fault::WrongRequest);
        }
        match answer {
            Answer::Answered { response, .. } => {
                let ids: Vec<_> = self.questions.iter().map(|question| question.id.as_str()).collect();
                if let Some(problem) = user_input::response_problem(&ids, &response) {
                    return Err(Fault::InvalidAnswer {
                        response,
                        message: format!("the user-input broker returned {problem}"),
                    });
                }
                Ok(Settlement::Answered {
                    result: response.clone(),
                    response,
                })
            }
            Answer::Unanswered { .. } => Ok(Settlement::Unanswered {
                result: json!({
                    "answered": false,
                    "reason": user_input::timeout_message(f64::from(deadline_ms.ok_or(Fault::WrongRequest)?)),
                }),
            }),
            Answer::Aborted { .. } => Ok(Settlement::Aborted),
            Answer::Failed { thrown, .. } => Ok(Settlement::Failed(thrown.with_text())),
        }
    }
}

impl Answer {
    fn id(&self) -> &RequestId {
        match self {
            Self::Answered { request_id, .. }
            | Self::Unanswered { request_id }
            | Self::Aborted { request_id }
            | Self::Failed { request_id, .. } => request_id,
        }
    }
}

impl Question {
    fn admit(value: &Value, index: usize, ids: &mut HashSet<String>) -> Result<Self, String> {
        let path = format!("questions[{index}]");
        if !value.is_object() {
            return Err(format!("{path} must be an object"));
        }
        let id = text(value, "id", &path)?;
        let mut bytes = id.bytes();
        if !bytes.next().is_some_and(|first| first.is_ascii_lowercase())
            || !bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return Err(format!("{path}.id must be snake_case"));
        }
        if !ids.insert(id.clone()) {
            return Err(format!("question id \"{id}\" is duplicated"));
        }
        let header = text(value, "header", &path)?;
        let question = text(value, "question", &path)?;
        let rows = value
            .get("options")
            .and_then(Value::as_array)
            .filter(|rows| (2..=3).contains(&rows.len()))
            .ok_or_else(|| format!("{path}.options must contain two or three choices"))?;
        let options = rows
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let path = format!("{path}.options[{index}]");
                if !value.is_object() {
                    return Err(format!("{path} must be an object"));
                }
                Ok(Choice {
                    label: text(value, "label", &path)?,
                    description: text(value, "description", &path)?,
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            id,
            header,
            question,
            options,
            allow_free_form: true,
        })
    }
}

fn text(value: &Value, key: &str, path: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !js_trim(text).is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("{path}.{key} must be a non-empty string"))
}

#[cfg(test)]
mod tests {
    use super::{ASK, Answer, Fault, Request, RequestId, Settlement, ToolCall};
    use serde_json::json;

    #[test]
    fn clarification_addresses_the_open_call_and_checks_every_answer() -> Result<(), String> {
        let call = ToolCall {
            call_id: "active".into(),
            tool_name: ASK.into(),
            raw_arguments: json!({ "questions": [
                {"id": "store", "header": "Store", "question": "Select a store.", "options": [
                    {"label": "A", "description": "First option"}, {"label": "B", "description": "Second option"}
                ]}
            ] })
            .to_string(),
        };
        let request = Request::admit(&call, (1, 3)).map_err(|failure| failure.message)?;
        let other = Answer::Unanswered {
            request_id: RequestId("different".into()),
        };
        assert!(matches!(request.receive(other, Some(10)), Err(Fault::WrongRequest)));

        let blank = Answer::Answered {
            request_id: RequestId("active".into()),
            response: json!({"answers":{"store":{"answers":[" "]}}}),
        };
        assert!(matches!(
            request.receive(blank, Some(10)),
            Err(Fault::InvalidAnswer { .. })
        ));

        let response = json!({"answers":{"store":{"answers":["A"]}}});
        let valid = Answer::Answered {
            request_id: RequestId("active".into()),
            response: response.clone(),
        };
        assert!(matches!(request.receive(valid, None), Ok(Settlement::Answered { result, .. }) if result == response));
        let timeout = Answer::Unanswered {
            request_id: RequestId("active".into()),
        };
        assert!(matches!(
            request.receive(timeout, Some(1000)),
            Ok(Settlement::Unanswered { .. })
        ));
        Ok(())
    }
}
