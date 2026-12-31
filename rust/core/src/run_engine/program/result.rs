//! Project only the reviewed structured result to a program.
use super::retained::{Definition, Input, Provenance, Refused, Schema, Store};
use crate::{
    agent_loop::program_constants as codes,
    run_engine::{Fault, ToolId, ToolResult, wire::WireFault},
    tool_output::{schema::Verdict, schema_tree::captured::Schema as OutputSchema},
};
use serde::Serialize;
use serde_json::{Value, value::RawValue};

pub(super) struct Source {
    pub(super) owner: ToolId,
    pub(super) tool: Definition,
    pub(super) name: String,
    pub(super) child: String,
    pub(super) parent: String,
}

pub(super) struct Retention {
    pub(super) source: Source,
    pub(super) at: u64,
}

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Output {
    Available(Available),
    Refused { ok: bool, code: String, message: String },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Available {
    pub(super) ok: bool,
    pub(super) value: Value,
    pub(super) schema: Schema,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) handle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) retain_refused: Option<Refused>,
}

impl Output {
    pub(super) fn retained_handle(&self) -> Option<&String> {
        match self {
            Self::Available(value) => value.handle.as_ref(),
            Self::Refused { .. } => None,
        }
    }
}

pub(super) fn expose(
    result: ToolResult,
    (name, schema): (&str, Option<&OutputSchema>),
    retain: Option<(Retention, &mut Store)>,
) -> Result<Output, WireFault> {
    if let Some(error) = result.error {
        return Ok(refused(error.code, error.message));
    }
    let Some(value) = result.value else {
        return Ok(refused(
            codes::STRUCTURED_OUTPUT_UNAVAILABLE.into(),
            format!("\"{name}\" returned no structured value the program may read"),
        ));
    };
    structured(value, (name, schema), retain)
}

pub(super) fn structured(
    value: Value,
    (name, schema): (&str, Option<&OutputSchema>),
    retain: Option<(Retention, &mut Store)>,
) -> Result<Output, WireFault> {
    let verdict = schema.map_or(Verdict::Unsupported, |schema| schema.validate(&value));
    let schema = match verdict {
        Verdict::Invalid => {
            return Ok(refused(
                codes::OUTPUT_SCHEMA_MISMATCH.into(),
                format!("\"{name}\" returned a value outside its declared output schema"),
            ));
        }
        Verdict::Valid => Schema::Validated,
        Verdict::Unsupported => Schema::Unchecked,
    };
    let (handle, retain_refused) = match retain {
        None => (None, None),
        Some((retain, store)) => match store.save(retained_value(retain, &value, schema)?) {
            Ok(handle) => (Some(handle), None),
            Err(reason) => (None, Some(reason)),
        },
    };
    Ok(Output::Available(Available {
        ok: true,
        value,
        schema,
        handle,
        retain_refused,
    }))
}

fn retained_value(retain: Retention, value: &Value, schema: Schema) -> Result<Input, WireFault> {
    let Source {
        owner,
        tool,
        name,
        child,
        parent,
    } = retain.source;
    let value = RawValue::from_string(crate::run_engine::wire::encode(value)?)
        .map_err(|_| WireFault::Run(Fault::InvalidModelOutput))?;
    Ok(Input {
        owner,
        source: tool,
        provenance: Provenance {
            tool_name: name,
            call_id: child,
            parent_call_id: parent,
            stored_at: retain.at,
        },
        value,
        schema,
    })
}

pub(super) fn refused(code: String, message: String) -> Output {
    Output::Refused {
        ok: false,
        code,
        message,
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum Publication<'a> {
    Step {
        step: Box<super::child::Step<'a>>,
    },
    Rejected {
        ok: bool,
        code: &'static str,
        message: String,
    },
    Completed {
        #[serde(skip_serializing_if = "Option::is_none")]
        retained: Option<String>,
        result: Output,
    },
    Fatal {
        error: u32,
    },
    ToolFailed {
        error: u32,
    },
}
