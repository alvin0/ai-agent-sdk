//! Match the history image contract's arithmetic size only for supported
//! shapes. Object keys, repeated field reads, and the JSON fallback are observable.
use super::{Images, Js, JsResult, Type};

impl<J: Js> Images<J> {
    pub(super) fn image_width(&self, image: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.equal(&js.get_static(image, "type")?, &js.string("text")) {
            return Ok(js.number(23. + quoted(js, js.get_static(image, "text")?)?));
        }
        if !self.canonical(image)? {
            return self.api("serializedBytes", std::slice::from_ref(image));
        }
        let source = js.get_static(image, "source")?;
        let base = js.string("base64");
        let source_bytes = if js.equal(&js.get_static(&source, "kind")?, &base) {
            let mut size = r#"{"kind":"","mediaType":"","data":""}"#.len() as f64;
            for key in ["kind", "mediaType", "data"] {
                let value = js.get_static(&source, key)?;
                let length = match js.string_units(&value) {
                    Some(n) => n,
                    None => js.numeric(&js.get_static(&value, "length")?).unwrap_or(f64::NAN),
                };
                size += length;
            }
            size
        } else {
            let key = if js.equal(&js.get_static(&source, "kind")?, &js.string("url")) {
                "url"
            } else {
                "fileId"
            };
            let locator = if js.equal(&js.get_static(&source, "kind")?, &js.string("url")) {
                "url"
            } else {
                "fileId"
            };
            let value = js.get_static(&source, locator)?;
            r#"{"kind":,"":}"#.len() as f64
                + key.len() as f64
                + quoted(js, js.get_static(&source, "kind")?)?
                + quoted(js, value)?
        };
        let mut width = r#"{"type":"image","source":}"#.len() as f64 + source_bytes;
        if !js.is_undefined(&js.get_static(image, "detail")?) {
            width += r#","detail":"#.len() as f64 + quoted(js, js.get_static(image, "detail")?)?;
        }
        Ok(js.number(width))
    }

    fn canonical(&self, image: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let source = js.get_static(image, "source")?;
        let keys: &[&str] = match js.text(&js.get_static(&source, "kind")?).as_deref() {
            Some("base64") => &["kind", "mediaType", "data"],
            Some("url") => &["kind", "url"],
            Some("file") => &["kind", "fileId"],
            _ => return Ok(false),
        };
        if !known(js, image, &["type", "source", "detail"])?
            || (!js.is_undefined(&js.get_static(image, "detail")?)
                && js.type_of(&js.get_static(image, "detail")?) != Type::String)
            || !known(js, &source, keys)?
        {
            return Ok(false);
        }
        if !js.equal(&js.get_static(&source, "kind")?, &js.string("base64")) {
            return Ok(true);
        }
        let pattern = js.get_static(&self.api, "safeData")?;
        Ok(js.truthy(&js.call_static(&pattern, "test", &[js.get_static(&source, "data")?])?))
    }
}

fn known<J: Js>(js: J, value: &J::Value, keys: &[&str]) -> JsResult<J, bool> {
    let fields = js.call_static(&js.global_value("Object")?, "keys", std::slice::from_ref(value))?;
    Ok(js
        .elements(&fields)?
        .iter()
        .all(|k| js.text(k).is_some_and(|key| keys.contains(&key.as_str()))))
}

fn quoted<J: Js>(js: J, value: J::Value) -> JsResult<J, f64> {
    Ok(js.utf8_bytes(&js.stringify(value)?).unwrap_or_default())
}
