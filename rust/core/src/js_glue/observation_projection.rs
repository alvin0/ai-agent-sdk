use super::{Js, JsResult, Type, deep_freeze, leaf_effect};
use serde_json::Value;

pub(super) fn project<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let mut capture = Capture {
        js,
        event: js.get_static(args, "1")?,
        data: None,
        report: None,
        reported: None,
        estimated: None,
        level: js.undefined(),
        fields: None,
    };
    let projection = leaf_effect::observation(js, &operation, &Value::Null, |kind, key| {
        capture.effect(kind, key.as_str().unwrap_or_default())
    })?;
    if projection.is_null() {
        return Ok(js.undefined());
    }
    let value = leaf_effect::decode(js, &projection)?;
    match operation.as_str() {
        "projectLogHost" => {
            js.set_static(&value, "level", &capture.level)?;
            js.set_static(&value, "fields", &capture.fields.unwrap_or_else(|| js.undefined()))?;
            leaf_effect::freeze(js, value)
        }
        "projectMetricsHost" => deep_freeze::freeze(js, value),
        _ => leaf_effect::freeze(js, value),
    }
}

struct Capture<J: Js> {
    js: J,
    event: J::Value,
    data: Option<J::Value>,
    report: Option<J::Value>,
    reported: Option<Option<J::Value>>,
    estimated: Option<Option<J::Value>>,
    level: J::Value,
    fields: Option<J::Value>,
}

impl<J: Js> Capture<J> {
    fn effect(&mut self, kind: &str, key: &str) -> JsResult<J, Value> {
        let js = self.js;
        let value = match kind {
            "event" => js.get(&self.event, key)?,
            "correlation" => js.get(&js.get_static(&self.event, "correlation")?, key)?,
            "data" if key != "level" => js.get(&self.data()?, key)?,
            "error" => {
                let error = record(js, js.get_static(&self.data()?, "error")?)?;
                read(js, error.as_ref(), key)?
            }
            "report" => read(js, self.report.as_ref(), key)?,
            "reported" => counter(js, self.report.as_ref(), &mut self.reported, ("reported", key))?,
            "estimated" => counter(js, self.report.as_ref(), &mut self.estimated, ("estimated", key))?,
            _ => self.control(kind)?,
        };
        leaf_effect::encode(js, value)
    }

    fn control(&mut self, kind: &str) -> JsResult<J> {
        let js = self.js;
        match kind {
            "data" => {
                self.level = js.get_static(&self.data()?, "level")?;
                Ok(js.null())
            }
            "logFields" => {
                self.fields = record(js, js.get_static(&self.data()?, "fields")?)?;
                Ok(js.boolean(self.fields.is_some()))
            }
            "logLevel" => js.global_call("String", std::slice::from_ref(&self.level)),
            "captureReport" => {
                self.report = record(js, js.get_static(&self.data()?, "usageReport")?)?;
                Ok(js.boolean(self.report.is_some()))
            }
            _ => Err(js.error("Error", &format!("Unknown event projection effect '{kind}'"))),
        }
    }

    fn data(&mut self) -> JsResult<J> {
        if let Some(value) = &self.data
            && !self.js.nullish(value)
        {
            return Ok(value.clone());
        }
        let value = self.js.get_static(&self.event, "data")?;
        self.data = Some(value.clone());
        Ok(value)
    }
}

fn read<J: Js>(js: J, source: Option<&J::Value>, key: &str) -> JsResult<J> {
    source.map_or_else(|| Ok(js.undefined()), |source| js.get(source, key))
}

fn record<J: Js>(js: J, value: J::Value) -> JsResult<J, Option<J::Value>> {
    Ok((js.type_of(&value) == Type::Object && !js.is_array(&value)?).then_some(value))
}

fn counter<J: Js>(
    js: J,
    report: Option<&J::Value>,
    cache: &mut Option<Option<J::Value>>,
    (section, key): (&str, &str),
) -> JsResult<J> {
    if cache.is_none() {
        *cache = Some(record(js, read(js, report, section)?)?);
    }
    read(js, cache.as_ref().and_then(Option::as_ref), key)
}
