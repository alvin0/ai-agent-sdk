use super::Js;
pub(super) fn batch_length<J: Js>(js: J, value: &J::Value) -> Option<u32> {
    let length = js
        .numeric(value)
        .filter(|&length| length > 0.0 && length <= f64::from(u32::MAX))?;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "JavaScript array length is a u32"
    )]
    Some(length as u32)
}
