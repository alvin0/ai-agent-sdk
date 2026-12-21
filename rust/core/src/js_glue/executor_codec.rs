use super::{Js, JsResult};
use crate::io::bridge::{EffectCompletion, EffectId, EncodedReply};

#[derive(Clone, Copy)]
#[repr(u8)]
pub(super) enum CompletionKind {
    Json = 0,
    Bytes = 1,
    Failure = 2,
    Unit = 3,
}

impl CompletionKind {
    pub(super) fn encode<J: Js>(self, js: J) -> J::Value {
        js.number(f64::from(self as u8))
    }

    pub(super) fn header(self, id: u32, direct_emit: bool) -> f64 {
        f64::from(id) * 8.0 + f64::from(self as u8) + 4.0 * f64::from(u8::from(direct_emit))
    }

    fn decode(n: u32) -> Option<Self> {
        match n {
            0 => Some(Self::Json),
            1 => Some(Self::Bytes),
            2 => Some(Self::Failure),
            3 => Some(Self::Unit),
            _ => None,
        }
    }
}

pub(super) fn effect_id<J: Js>(js: J, value: &J::Value) -> JsResult<J, u32> {
    let Some(number) = js
        .numeric(value)
        .filter(|id| *id >= 0.0 && *id <= f64::from(u32::MAX) && id.fract() == 0.0)
    else {
        return Err(js.error("TypeError", "Invalid Rust effect id"));
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Validated integral u32 range"
    )]
    Ok(number as u32)
}

pub fn decode_task_completions<J: Js>(js: J, values: &J::Value) -> JsResult<J, Vec<EffectCompletion>> {
    if js.nullish(values) {
        return Ok(Vec::new());
    }
    let invalid_batch = || js.error("TypeError", "Invalid Rust effect completion batch");
    if !js.is_array(values)? {
        return Err(invalid_batch());
    }
    let values = js.elements(values)?;
    let (rows, remainder) = values.as_chunks::<3>();
    if !remainder.is_empty() {
        return Err(invalid_batch());
    }
    rows.iter()
        .map(|[id, kind, value]| decode_task_completion(js, id, kind, value))
        .collect()
}

pub fn decode_task_completion_header<J: Js>(
    js: J,
    header: f64,
    value: &J::Value,
) -> JsResult<J, (EffectCompletion, bool)> {
    let invalid_reply = || js.error("TypeError", "Invalid Rust effect completion");
    let limit = f64::from(u32::MAX) * 8.0 + 7.0;
    if !(0.0..=limit).contains(&header) || header.fract() != 0.0 {
        return Err(invalid_reply());
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "validated integral 35-bit completion header"
    )]
    let header = header as u64;
    let id = u32::try_from(header >> 3).map_err(|_| invalid_reply())?;
    let tag = u32::try_from(header & 3).map_err(|_| invalid_reply())?;
    let completion = decode_reply(js, id, tag, value)?;
    Ok((completion, header & 4 != 0))
}

fn decode_task_completion<J: Js>(
    js: J,
    id: &J::Value,
    kind: &J::Value,
    value: &J::Value,
) -> JsResult<J, EffectCompletion> {
    decode_reply(js, effect_id(js, id)?, effect_id(js, kind)?, value)
}

fn decode_reply<J: Js>(js: J, id: u32, kind: u32, value: &J::Value) -> JsResult<J, EffectCompletion> {
    let invalid_reply = || js.error("TypeError", "Invalid Rust effect completion");
    let kind = CompletionKind::decode(kind).ok_or_else(invalid_reply)?;
    typed_reply(js, id, kind, value)
}

pub(super) fn typed_reply<J: Js>(
    js: J,
    id: u32,
    kind: CompletionKind,
    value: &J::Value,
) -> JsResult<J, EffectCompletion> {
    let invalid_reply = || js.error("TypeError", "Invalid Rust effect completion");
    let text = || js.text(value).ok_or_else(invalid_reply);
    let reply = match kind {
        CompletionKind::Json => EncodedReply::Json(text()?),
        CompletionKind::Bytes => {
            EncodedReply::Bytes((!js.nullish(value)).then(|| js.copy_effect_bytes(value)).transpose()?)
        }
        CompletionKind::Failure => EncodedReply::Failure(text()?),
        CompletionKind::Unit => EncodedReply::Unit,
    };
    Ok(EffectCompletion {
        id: EffectId(id),
        reply,
    })
}
