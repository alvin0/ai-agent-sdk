use crate::binding_error;
use napi::Env;
use napi::bindgen_prelude::{Error, FromNapiValue, JsObjectValue, Result, TypedArrayType};

#[expect(
    deprecated,
    reason = "The napi-rs legacy view exposes the actual backing buffer handle"
)]
type TypedView = napi::JsTypedArray;

pub(super) trait TypedElement: FromNapiValue {
    const KIND: TypedArrayType;
}

impl TypedElement for u8 {
    const KIND: TypedArrayType = TypedArrayType::Uint8;
}

impl TypedElement for u16 {
    const KIND: TypedArrayType = TypedArrayType::Uint16;
}

impl TypedElement for u32 {
    const KIND: TypedArrayType = TypedArrayType::Uint32;
}

impl TypedElement for f64 {
    const KIND: TypedArrayType = TypedArrayType::Float64;
}

/// Snapshot the actual view through the engine. Older runtimes can classify a
/// SharedArrayBuffer as a local ArrayBuffer, and process.versions is mutable.
pub(super) fn prepare_typed_array<'env, T: TypedElement>(_: &Env, input: &impl JsObjectValue<'env>) -> Result<Vec<T>> {
    let metadata = TypedView::from_unknown(input.to_unknown())?.into_value()?;
    #[expect(deprecated, reason = "Only the legacy view exposes the actual typed view length")]
    let (kind, element_count) = (metadata.typedarray_type, metadata.length);
    if kind != T::KIND {
        return Err(Error::from_reason("unexpected SDK typed array kind"));
    }
    let length = u32::try_from(element_count).map_err(binding_error)?;
    let mut copied = Vec::new();
    copied.try_reserve_exact(element_count).map_err(binding_error)?;
    for index in 0..length {
        copied.push(input.get_element(index)?);
    }
    Ok(copied)
}
