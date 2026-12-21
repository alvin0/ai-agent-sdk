use super::{Js, JsResult};
use crate::tool::grant;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, _hooks: &J::Value) -> JsResult<J> {
    let input = js.get(args, "1")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("section") => section(js, input),
        _ => Err(js.error("TypeError", "Unknown nested tool operation")),
    }
}

fn section<J: Js>(js: J, input: J::Value) -> JsResult<J> {
    let pieces = js.call(&js.global_value("Array")?, "from", &[input])?;
    let mut points = Vec::new();
    for piece in js.elements(&pieces)? {
        let value = js.call(&piece, "codePointAt", &[js.number(0.0)])?;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "JavaScript code point is a u32"
        )]
        let point = js.numeric(&value).unwrap_or_default() as u32;
        points.push(point);
    }
    Ok(js.string(&grant::section_id(points)))
}
