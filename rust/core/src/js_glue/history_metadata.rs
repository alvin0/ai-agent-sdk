use super::{Js, JsResult, Type, model_metadata};
use crate::history::{
    validate_history_end_fields, validate_history_metadata, validate_history_prune_fields, validate_history_tool_fields,
};

const USAGE_FIELDS: [&str; 6] = [
    "inputTokens",
    "outputTokens",
    "totalTokens",
    "cacheReadTokens",
    "cacheWriteTokens",
    "reasoningTokens",
];

pub(super) fn validate<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let phase = js.get_static(args, "0")?;
    let event = js.get_static(args, "1")?;
    let path = js.get_static(args, "2")?;
    let extra = js.get_static(args, "3")?;
    check(js, js.text(&phase).as_deref().unwrap_or_default(), (event, path), extra)?;
    Ok(js.undefined())
}

pub(super) fn check<J: Js>(
    js: J,
    phase: &str,
    (event, path): (J::Value, J::Value),
    extra: J::Value,
) -> JsResult<J, ()> {
    let metadata = Metadata { js, event, path };
    match phase {
        "assistant" => metadata.assistant(),
        "toolCall" => metadata.tool_call(js.truthy(&extra)),
        "toolResult" => metadata.tool_result(extra),
        "prune" => metadata.prune(model_metadata::number(js, extra)?),
        "summary" => metadata.summary(),
        "end" => metadata.end(),
        _ => Err(js.error("TypeError", "Unknown history metadata phase")),
    }
}

struct Metadata<J: Js> {
    js: J,
    event: J::Value,
    path: J::Value,
}

impl<J: Js> Metadata<J> {
    fn get(&self, field: &'static str) -> JsResult<J> {
        self.js.get_static(&self.event, field)
    }

    fn number(&self, field: &'static str) -> JsResult<J, f64> {
        Ok(self.js.numeric(&self.get(field)?).unwrap_or(f64::NAN))
    }

    fn optional(&self, field: &'static str) -> JsResult<J, f64> {
        Ok(optional(self.js, &self.get(field)?))
    }

    fn trimmed(&self, field: &'static str) -> JsResult<J, f64> {
        let js = self.js;
        let value = self.get(field)?;
        if js.type_of(&value) != Type::String {
            return Ok(0.0);
        }
        model_metadata::number(js, js.get_static(&js.call_static(&value, "trim", &[])?, "length")?)
    }

    fn usage(&self) -> JsResult<J, [f64; 7]> {
        let js = self.js;
        let usage = self.get("usage")?;
        if js.type_of(&usage) != Type::Object || js.is_array(&usage)? {
            let mut result = [0.0; 7];
            if !js.is_undefined(&usage)
                && let Some(shape) = result.first_mut()
            {
                *shape = 2.0;
            }
            return Ok(result);
        }
        let mut values = [1.0; 7];
        for (name, slot) in USAGE_FIELDS.into_iter().zip(values.iter_mut().skip(1)) {
            *slot = optional(js, &js.get_static(&usage, name)?);
        }
        Ok(values)
    }

    fn assistant(&self) -> JsResult<J, ()> {
        let js = self.js;
        let interrupted = self.get("interrupted")?;
        let flag = if js.is_undefined(&interrupted) {
            0.0
        } else if js.equal(&interrupted, &js.boolean(true)) {
            1.0
        } else {
            2.0
        };
        let usage = self.usage()?;
        let omitted = self.optional("omittedImages")?;
        let mut facts = vec![flag];
        facts.extend(usage);
        facts.push(omitted);
        let code = self.policy(1, &facts)?;
        match code {
            1 => self.reject(".interrupted must be true when present"),
            9 => self.reject(".omittedImages must be a positive integer when present"),
            _ => self.check_usage(code.saturating_sub(1)),
        }
    }

    fn tool_call(&self, duplicate: bool) -> JsResult<J, ()> {
        let js = self.js;
        let name = self.trimmed("name")?;
        let args = js.type_of(&self.get("rawArguments")?) == Type::String;
        let code = validate_history_tool_fields(2, u32::from(duplicate) | (u32::from(args) << 1), name)
            .map_err(|error| js.error("Error", &error.to_string()))?;
        match code {
            1 => {
                let message = js.call_static(
                    &js.string("duplicate tool-call event id '"),
                    "concat",
                    &[self.get("callId")?, js.string("'")],
                )?;
                Err(js.throw(js.new_instance("TypeError", &[message])?))
            }
            2 => self.reject(".name must be a non-empty string"),
            3 => self.reject(".rawArguments must be a string"),
            _ => Ok(()),
        }
    }

    fn tool_result(&self, call_id: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let block = js.get_static(&self.get("content")?, "0")?;
        let source = self.get("source")?;
        let source_matches = js.equal(&js.get_static(&source, "kind")?, &js.string("tool"))
            && js.equal(&js.get_static(&source, "callId")?, &call_id);
        let is_result = js.equal(&js.opt_get_static(&block, "type")?, &js.string("tool-result"));
        let is_user = js.equal(&self.get("role")?, &js.string("user"));
        let count = model_metadata::number(js, js.get_static(&self.get("content")?, "length")?)?;
        let matches = is_result && js.equal(&js.get_static(&block, "toolCallId")?, &call_id);
        let flags = u32::from(source_matches)
            | (u32::from(is_user) << 1)
            | (u32::from(is_result) << 2)
            | (u32::from(matches) << 3);
        let code =
            validate_history_tool_fields(3, flags, count).map_err(|error| js.error("Error", &error.to_string()))?;
        self.reject_code(
            code,
            &[
                ".source.callId must match its tool-result event",
                " must carry exactly one matching tool-result block",
            ],
        )
    }

    fn prune(&self, seq: f64) -> JsResult<J, ()> {
        let code = validate_history_prune_fields(
            self.number("originalSeq")?,
            seq,
            self.number("charsBefore")?,
            self.number("charsAfter")?,
        );
        self.reject_code(
            code,
            &[
                ".originalSeq must be a positive integer",
                ".originalSeq must reference an earlier entry",
                ".charsBefore must be a non-negative integer",
                ".charsAfter must be a non-negative integer",
                ".charsAfter cannot exceed charsBefore",
            ],
        )
    }

    fn summary(&self) -> JsResult<J, ()> {
        let mut facts = vec![
            self.number("estimatedTokensBefore")?,
            self.number("estimatedTokensAfter")?,
            self.trimmed("provider")?,
            self.trimmed("model")?,
        ];
        facts.extend(self.usage()?);
        let code = self.policy(5, &facts)?;
        if code > 5 {
            return self.check_usage(code - 5);
        }
        self.reject_code(
            code,
            &[
                ".estimatedTokensBefore must be a non-negative integer",
                ".estimatedTokensAfter must be a non-negative integer",
                ".estimatedTokensAfter cannot exceed estimatedTokensBefore",
                ".provider must be a non-empty string",
                ".model must be a non-empty string",
            ],
        )
    }

    fn end(&self) -> JsResult<J, ()> {
        let threshold = self.optional("thresholdTokens")?;
        let non_compactable = self.optional("estimatedNonCompactableTokens")?;
        let backoff = self.get("backoffReason")?;
        let tag = match self.js.text(&backoff).as_deref() {
            Some("low-savings") => 1.0,
            Some("unreachable-threshold") => 2.0,
            _ if self.js.is_undefined(&backoff) => 0.0,
            _ => 3.0,
        };
        let code = validate_history_end_fields(threshold, non_compactable, tag, self.optional("cooldownSteps")?);
        self.reject_code(
            code,
            &[
                ".thresholdTokens must be a positive integer",
                ".estimatedNonCompactableTokens must be a non-negative integer",
                ".backoffReason is invalid",
                ".cooldownSteps must be a positive integer",
                ".backoffReason and cooldownSteps must be set together",
                ".backoffReason requires thresholdTokens",
            ],
        )
    }

    fn policy(&self, phase: u32, facts: &[f64]) -> JsResult<J, u32> {
        validate_history_metadata(phase, facts).map_err(|error| self.js.error("Error", &error.to_string()))
    }

    fn check_usage(&self, code: u32) -> JsResult<J, ()> {
        if code == 1 {
            return self.reject(".usage must be an object");
        }
        let field = code
            .checked_sub(2)
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| USAGE_FIELDS.get(index));
        if let Some(field) = field {
            return self.reject(&format!(".usage.{field} must be a non-negative integer"));
        }
        Ok(())
    }

    fn reject_code(&self, code: u32, messages: &[&str]) -> JsResult<J, ()> {
        let message = code
            .checked_sub(1)
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| messages.get(index));
        if let Some(message) = message {
            return self.reject(message);
        }
        Ok(())
    }

    fn reject(&self, suffix: &str) -> JsResult<J, ()> {
        let js = self.js;
        let message = js.call_static(&self.path, "concat", &[js.string(suffix)])?;
        Err(js.throw(js.new_instance("TypeError", &[message])?))
    }
}

fn optional<J: Js>(js: J, value: &J::Value) -> f64 {
    if js.is_undefined(value) {
        return f64::NEG_INFINITY;
    }
    js.numeric(value)
        .filter(|value| *value != f64::NEG_INFINITY)
        .unwrap_or(f64::NAN)
}
