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

/// Read the actual view through the engine. Older runtimes can classify a
/// SharedArrayBuffer as a local ArrayBuffer, and process.versions is mutable.
pub(super) fn typed_array_elements<'a, 'env, T: TypedElement>(
    input: &'a impl JsObjectValue<'env>,
) -> Result<impl ExactSizeIterator<Item = Result<T>> + DoubleEndedIterator + 'a> {
    let metadata = TypedView::from_unknown(input.to_unknown())?.into_value()?;
    #[expect(deprecated, reason = "Only the legacy view exposes the actual typed view length")]
    let (kind, element_count) = (metadata.typedarray_type, metadata.length);
    if kind != T::KIND {
        return Err(Error::from_reason("unexpected SDK typed array kind"));
    }
    let length = u32::try_from(element_count).map_err(binding_error)?;
    Ok((0..length).map(|index| input.get_element(index)))
}

pub(super) fn prepare_typed_array<'env, T: TypedElement>(_: &Env, input: &impl JsObjectValue<'env>) -> Result<Vec<T>> {
    let elements = typed_array_elements(input)?;
    let mut copied = Vec::new();
    copied.try_reserve_exact(elements.len()).map_err(binding_error)?;
    for element in elements {
        copied.push(element?);
    }
    Ok(copied)
}

pub(super) fn unpack_f64_words(units: &[u16]) -> Option<impl ExactSizeIterator<Item = f64> + '_> {
    let (values, remainder) = units.as_chunks::<4>();
    remainder.is_empty().then(|| {
        values.iter().map(|words| {
            // The host reinterprets Float64Array storage as native-endian 16-bit words.
            let [[a, b], [c, d], [e, f], [g, h]] = words.map(u16::to_ne_bytes);
            f64::from_ne_bytes([a, b, c, d, e, f, g, h])
        })
    })
}
