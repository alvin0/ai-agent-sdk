//! Output reservation and model ceiling policy shared by the native and WASM hosts.

mod action;
pub mod metadata;
pub mod reservation;
pub mod window;

/// Call configuration takes precedence over an adapter's advertised context window.
pub(crate) fn selected_window<T, E>(
    configured: Option<T>,
    advertised: impl FnOnce() -> Result<Option<T>, E>,
) -> Result<Option<T>, E> {
    configured.map_or_else(advertised, |window| Ok(Some(window)))
}

/// Reserve output before measuring pressure. Read defaults only when needed, then fall back
/// to at most half the context window. Bindings keep their original explicit values.
pub(crate) fn output_reserve<T, E>(
    requested: Option<T>,
    default: impl FnOnce() -> Result<Option<T>, E>,
    capacity: impl FnOnce() -> Result<(f64, f64), E>,
    number: impl FnOnce(f64) -> T,
) -> Result<T, E> {
    if let Some(tokens) = requested {
        return Ok(tokens);
    }
    if let Some(tokens) = default()? {
        return Ok(tokens);
    }
    let (window, ceiling) = capacity()?;
    let half = (window / 2.0).floor();
    Ok(number(if ceiling.is_nan() || half.is_nan() {
        f64::NAN
    } else {
        ceiling.min(half)
    }))
}

/// Default output is capped to the provider ceiling and omitted when it leaves
/// no room for input. Omitted limits are represented by positive infinity.
#[must_use]
pub fn default_output(requested: f64, output_ceiling: f64, context_window: f64) -> f64 {
    if requested.is_nan() || output_ceiling.is_nan() {
        return f64::NAN;
    }
    let capped = if requested == 0.0 && output_ceiling == 0.0 {
        // JavaScript Math.min preserves a negative zero from either argument.
        if requested.is_sign_negative() || output_ceiling.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else {
        requested.min(output_ceiling)
    };
    if capped >= context_window {
        f64::INFINITY
    } else {
        capped
    }
}

/// The combined window of a model that declares none. The host exports the
/// same number as `DEFAULT_CONTEXT_WINDOW`.
pub const DEFAULT_WINDOW: u32 = 200_000;

/// Whether a call has room for its output in the window of a model without
/// metadata. An explicit window replaces the default one.
#[must_use]
pub fn fits_default_model(max_tokens: Option<f64>, window: Option<f64>) -> bool {
    max_tokens.is_some_and(|tokens| tokens < window.unwrap_or_else(|| f64::from(DEFAULT_WINDOW)))
}

/// Technical and provider-output ceilings are inclusive. An output reservation
/// must leave at least one token of the combined window available for input.
#[must_use]
pub fn token_limit_exceeded(requested: f64, limit: f64, reserve_input: bool) -> bool {
    if reserve_input {
        requested >= limit
    } else {
        requested > limit
    }
}

#[derive(Clone, Copy)]
#[repr(u32)]
pub enum ModelInputFact {
    UnsupportedImage = 0,
    UnsupportedDocument = 1,
    ImagePolicy = 2,
    DocumentPolicy = 3,
}

#[repr(u32)]
pub enum ModelInputPlan {
    Preserve = 0,
    ProjectImage = 1,
    ProjectDocument = 2,
    ProjectBoth = 3,
    InvalidImagePolicy = 4,
    InvalidDocumentPolicy = 5,
    RequireImage = 6,
    RequireDocument = 7,
}

const MISSING: u32 = 0;
pub(crate) const STRICT: u32 = 1;
pub(crate) const PROJECT: u32 = 2;

fn validate_input_policy<E>(
    fact: ModelInputFact,
    read: &mut impl FnMut(ModelInputFact) -> Result<u32, E>,
) -> Result<bool, E> {
    Ok(read(fact)? == MISSING || read(fact)? == STRICT || read(fact)? == PROJECT)
}

/// Decide which model inputs must be projected or rejected. Read each fact at
/// its original decision point because a host property can be a live getter.
pub fn model_input_plan<E>(mut read: impl FnMut(ModelInputFact) -> Result<u32, E>) -> Result<ModelInputPlan, E> {
    let image = read(ModelInputFact::UnsupportedImage)? != 0;
    let document = read(ModelInputFact::UnsupportedDocument)? != 0;
    if !validate_input_policy(ModelInputFact::ImagePolicy, &mut read)? {
        return Ok(ModelInputPlan::InvalidImagePolicy);
    }
    if !validate_input_policy(ModelInputFact::DocumentPolicy, &mut read)? {
        return Ok(ModelInputPlan::InvalidDocumentPolicy);
    }
    if image && read(ModelInputFact::ImagePolicy)? == STRICT {
        return Ok(ModelInputPlan::RequireImage);
    }
    if document && read(ModelInputFact::DocumentPolicy)? == STRICT {
        return Ok(ModelInputPlan::RequireDocument);
    }
    Ok(match (image, document) {
        (false, false) => ModelInputPlan::Preserve,
        (true, false) => ModelInputPlan::ProjectImage,
        (false, true) => ModelInputPlan::ProjectDocument,
        (true, true) => ModelInputPlan::ProjectBoth,
    })
}

#[cfg(test)]
mod tests {
    use super::{MISSING, ModelInputFact, ModelInputPlan, default_output, model_input_plan, token_limit_exceeded};

    #[test]
    fn caps_defaults_but_drops_reservations_without_headroom() {
        assert_eq!(default_output(128.0, 64.0, 65.0), 64.0);
        assert_eq!(default_output(128.0, 64.0, 64.0), f64::INFINITY);
        assert_eq!(default_output(16.0, f64::INFINITY, f64::INFINITY), 16.0);
        assert!(default_output(0.0, -0.0, 4.0).is_sign_negative());
        assert!(default_output(-0.0, 0.0, 4.0).is_sign_negative());
    }

    #[test]
    fn reserves_input_without_rejecting_an_exact_output_ceiling() {
        assert!(!token_limit_exceeded(64.0, 64.0, false));
        assert!(token_limit_exceeded(64.0, 64.0, true));
        assert!(token_limit_exceeded(65.0, 64.0, false));
        assert!(!token_limit_exceeded(f64::NAN, 64.0, true));
    }

    #[test]
    fn rereads_policies_after_validation_before_projecting_unsupported_input() {
        let mut image_policy_reads = 0;
        let plan = model_input_plan(|fact| {
            Ok::<_, ()>(match fact {
                ModelInputFact::UnsupportedImage | ModelInputFact::UnsupportedDocument => 1,
                ModelInputFact::ImagePolicy => {
                    image_policy_reads += 1;
                    u32::from(image_policy_reads > 1)
                }
                ModelInputFact::DocumentPolicy => MISSING,
            })
        });
        assert!(matches!(plan, Ok(ModelInputPlan::RequireImage)));
        assert_eq!(image_policy_reads, 2);
    }
}
