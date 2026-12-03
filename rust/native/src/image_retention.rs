use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::image_retention::{self, ImageRetentionWindow};
use napi::Env;
use napi::bindgen_prelude::{Float64Array, Float64ArraySlice, Result};
use napi_derive::napi;

#[napi]
pub fn allocate_history_image_overflow(retained: f64, added: f64, keep_latest: f64) -> Float64Array {
    Float64Array::from(image_retention::allocate_history_image_overflow(
        retained,
        added,
        keep_latest,
    ))
}

#[napi]
pub fn image_retention_window(image_count: f64, limit: f64, keep_latest: bool) -> f64 {
    image_retention::image_retention_window(
        image_count,
        limit,
        if keep_latest {
            ImageRetentionWindow::KeepLatest
        } else {
            ImageRetentionWindow::PruneUpTo
        },
    )
}

#[napi]
pub fn summarize_image_retention(
    env: Env,
    deltas: Float64ArraySlice<'_>,
    receipt_start: u32,
    receipt_end: u32,
) -> Result<Float64Array> {
    let deltas = prepare_typed_array(&env, &deltas)?;
    let start = usize::try_from(receipt_start).map_err(binding_error)?;
    let end = usize::try_from(receipt_end).map_err(binding_error)?;
    let summary = image_retention::summarize_image_retention(&deltas, start..end).map_err(binding_error)?;
    Ok(Float64Array::from(summary.as_numbers()))
}
