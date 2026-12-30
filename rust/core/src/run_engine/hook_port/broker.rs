//! Typed admission of interactive tool approvals and questions.
use crate::{
    permission::{ApprovalPolicy, approval_policy},
    tool::approval,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Approval,
    UserInput,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Approval => "approval",
            Self::UserInput => "user-input",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "op")]
enum Request {
    Envelope {
        load: bool,
        keys: Vec<Option<String>>,
    },
    Store {
        load: bool,
        result: Value,
    },
    Checkpoint {
        code: Option<String>,
    },
    Admission {
        aborted: bool,
        cleanup: bool,
        prompt: bool,
        available: bool,
        listed: bool,
    },
    Notice {
        notice: String,
    },
    Question {
        reply: super::application::Reply,
        stopped: bool,
        parent: bool,
        cancelled: bool,
    },
    Child {
        stage: super::application::Stage,
    },
    Late {
        failures: Vec<bool>,
    },
    Open {
        broker: Kind,
        max: Option<f64>,
    },
    Admit {
        broker: Kind,
        fresh: bool,
        aborted: Option<bool>,
        duplicate: Option<String>,
        count: Option<u64>,
        max: u64,
    },
    Resolve {
        decision: String,
    },
    Response {
        form: crate::mode::user_input::Form,
        present: bool,
        texts: Option<bool>,
    },
    Persist {
        receipt: approval::Receipt<()>,
    },
}

fn open(broker: Kind, max: Option<f64>) -> Value {
    let supplied = max.map(|number| number.to_string().parse().unwrap_or(0));
    match approval::pending_limit(broker.name(), supplied) {
        Ok(_) => json!({"max":max.unwrap_or(f64::from(approval::DEFAULT_PENDING))}),
        Err(error) => json!({"error":error}),
    }
}

impl Request {
    fn decide(self) -> Value {
        match self {
            Self::Envelope { load, keys } => super::application::envelope(load, keys),
            Self::Store { load, result } => json!(crate::run_engine::session::memory_refusal(load, &result)),
            Self::Checkpoint { code } => json!(code.as_deref() == Some("TOOL_TEARDOWN_TIMEOUT")),
            Self::Admission {
                aborted,
                cleanup,
                prompt,
                available,
                listed,
            } => {
                json!({"detached":aborted && cleanup,"list":prompt && available && !listed})
            }
            Self::Notice { notice } => json!(notice == "approval-pending"),
            Self::Question {
                reply,
                stopped,
                parent,
                cancelled,
            } => super::application::question(reply, stopped, parent, cancelled),
            Self::Child { stage } => super::application::interrupt(stage),
            Self::Late { failures } => json!(failures.iter().position(|failed| *failed)),
            Self::Open { broker, max } => open(broker, max),
            Self::Admit {
                broker,
                fresh,
                aborted,
                duplicate,
                count,
                max,
            } => {
                let result = approval::admit(
                    (fresh, max),
                    || aborted.ok_or("signal"),
                    || Ok(duplicate),
                    || count.ok_or("occupancy"),
                );
                match result {
                    Err(read) => json!({"read":read}),
                    Ok(Ok(true)) => json!({"park":true}),
                    Ok(Ok(false)) => json!({"answer":"abort"}),
                    Ok(Err(error)) => json!({"error":error.message(broker.name())}),
                }
            }
            Self::Response { form, present, texts } => json!(form.problem(present, texts)),
            Self::Resolve { decision } => json!(approval_policy(&decision) != ApprovalPolicy::Invalid),
            Self::Persist { receipt } => json!(receipt.next()),
        }
    }
}

pub(crate) fn packet(value: &Value) -> Value {
    Request::deserialize(value).map_or(Value::Null, Request::decide)
}
