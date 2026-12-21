use super::{
    Js, JsResult, Type,
    session::freeze,
    skill_catalog::{from_json, to_json},
};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let method = js.get_static(args, "0")?;
    let hooks = js.get_static(args, "1")?;
    let provider = js.get_static(args, "2")?;
    let value = js.get_static(args, "3")?;
    let options = js.get_static(args, "4")?;
    let snapshot = Snapshot {
        js,
        current: value,
        source: js.undefined(),
        nested: js.undefined(),
        locator: js.undefined(),
        hooks,
    };
    if js.equal(&method, &js.string("catalog")) {
        snapshot.catalog(&provider, &options)
    } else {
        snapshot.reference()
    }
}

struct Snapshot<J: Js> {
    js: J,
    current: J::Value,
    source: J::Value,
    nested: J::Value,
    locator: J::Value,
    hooks: J::Value,
}

impl<J: Js> Snapshot<J> {
    fn catalog(mut self, provider: &J::Value, options: &J::Value) -> JsResult<J> {
        let result = self.read_catalog(provider, options);
        result.or_else(|error| {
            self.rethrow(
                error,
                ("Skill catalog snapshot is invalid", "SKILL_CATALOG_INVALID"),
                false,
            )
        })
    }

    fn read_catalog(&mut self, provider: &J::Value, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let initial = self.current.clone();
        let mut entries = js.undefined();
        let mut raw = js.undefined();
        let mut candidate = js.undefined();
        let mut reference = js.undefined();
        let mut candidates = Vec::new();
        let mut references = Vec::new();
        let strict = js.get_static(options, "strictCandidates")?;
        let input = js.record(&[
            ("provider", js.get_static(provider, "id")?),
            ("maxSkills", js.get_static(options, "maxSkills")?),
            ("maxBytes", js.get_static(options, "maxBytes")?),
            ("strict", if js.nullish(&strict) { js.boolean(false) } else { strict }),
        ])?;
        let revision = run(js, "providerCatalogSnapshot", input, |kind, payload| match kind {
            "catalogLength" => {
                let source = self.hook("objectValue", std::slice::from_ref(&initial))?;
                let rows = self.own(&source, js.string("candidates"), true)?;
                if !js.is_array(&rows)? {
                    return Ok(js.null());
                }
                entries = rows;
                self.own(&entries, js.string("length"), true)
            }
            "initialBytes" => initial_bytes(js, payload),
            "candidate" => {
                raw = js.undefined();
                raw = self.own(&entries, js.global_call("String", &[payload])?, true)?;
                self.current = raw.clone();
                Ok(js.undefined())
            }
            "diagnostic" => self.hook(
                "emitSkillCandidateDiagnostic",
                &[
                    js.get_static(options, "onDiagnostic")?,
                    js.get_static(provider, "id")?,
                    raw.clone(),
                    payload,
                ],
            ),
            "duplicate" => self.duplicate(&payload),
            "stage" => {
                candidate = self.hook("deepFreeze", &[self.attach(js.get_static(&payload, "0")?)?])?;
                reference = freeze(js, self.attach(js.get_static(&payload, "1")?)?)?;
                Ok(js.number(bytes(js, candidate.clone())? + bytes(js, reference.clone())?))
            }
            "commit" => {
                candidates.push(candidate.clone());
                references.push(reference.clone());
                Ok(js.undefined())
            }
            _ => self.effect(kind, payload),
        })?;
        publish(js, revision, (&candidates, &references))
    }

    fn duplicate(&self, payload: &J::Value) -> JsResult<J> {
        let js = self.js;
        let error = self.hook(
            "capabilityIdentityError",
            &[
                js.string("SKILL_ID_CONFLICT"),
                js.string("skill-id"),
                js.get_static(payload, "0")?,
                js.get_static(payload, "1")?,
            ],
        )?;
        Err(js.throw(error))
    }

    fn reference(mut self) -> JsResult<J> {
        let js = self.js;
        let result = run(js, "providerSkillReference", js.null(), |kind, payload| {
            self.effect(kind, payload)
        })
        .and_then(|value| self.attach(value))
        .and_then(|value| self.hook("deepFreeze", &[value]));
        result.or_else(|error| {
            self.rethrow(
                error,
                ("Persisted skill reference is invalid", "SKILL_REFERENCE_INVALID"),
                true,
            )
        })
    }

    fn rethrow(&self, error: J::Error, (message, code): (&str, &str), same_code: bool) -> JsResult<J> {
        let js = self.js;
        let value = js.caught(error)?;
        let constructor = js.get_static(&self.hooks, "AgentSdkError")?;
        if js.is_instance(&value, &constructor)?
            && (!same_code || js.equal(&js.get_static(&value, "code")?, &js.string(code)))
        {
            return Err(js.throw(value));
        }
        Err(js.throw(js.construct(&constructor, &[js.string(message), js.string(code)])?))
    }

    fn attach(&self, value: J::Value) -> JsResult<J> {
        if self.js.is_undefined(&self.locator) {
            return Ok(value);
        }
        super::agent::overlay(self.js, value, &[("locator", self.locator.clone())])
    }

    fn hook(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.hooks, key, args)
    }

    fn own(&self, target: &J::Value, key: J::Value, required: bool) -> JsResult<J> {
        self.hook("ownData", &[target.clone(), key, self.js.boolean(required)])
    }

    fn effect(&mut self, kind: &str, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        match kind {
            "object" => {
                self.source = self.hook("objectValue", std::slice::from_ref(&self.current))?;
                Ok(js.undefined())
            }
            "keys" => keys(js, &self.source),
            "field" => {
                let key = js.get_static(&payload, "0")?;
                let optional = js.truthy(&js.get_static(&payload, "1")?);
                scalar(js, self.own(&self.source, key, !optional)?)
            }
            "invocation" | "resourceBase" => {
                let value = self.own(&self.source, js.string(kind), false)?;
                if js.is_undefined(&value) {
                    return Ok(js.null());
                }
                self.nested = self.hook("objectValue", &[value])?;
                keys(js, &self.nested)
            }
            "nested" => scalar(js, self.own(&self.nested, payload, true)?),
            "locator" => {
                let raw = self.own(&self.source, js.string("locator"), false)?;
                self.locator = if js.is_undefined(&raw) {
                    raw
                } else {
                    let limits = js.get_static(&self.hooks, "locatorLimits")?;
                    let snapshot = self.hook("snapshotJsonValue", &[raw, limits])?;
                    self.hook("markCapturedLocator", &[snapshot])?
                };
                Ok(js.undefined())
            }
            _ => Err(js.error("Error", &format!("Unexpected skill snapshot effect '{kind}'"))),
        }
    }
}

fn run<J: Js>(
    js: J,
    operation: &str,
    input: J::Value,
    mut effect: impl FnMut(&str, J::Value) -> JsResult<J>,
) -> JsResult<J> {
    let input = to_json(js, input)?;
    let mut errors = Vec::new();
    let result = crate::skill::dispatch(operation, &input, &mut |kind, payload| {
        from_json(js, payload)
            .and_then(|payload| effect(kind, payload))
            .and_then(|value| to_json(js, value))
            .map_err(|error| {
                let handle = errors.len();
                errors.push(Some(error));
                json!({"handle": handle})
            })
    });
    match result {
        Ok(value) => from_json(js, value),
        Err(fault) => {
            let handle = fault
                .get("handle")
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok());
            Err(handle
                .and_then(|index| errors.get_mut(index))
                .and_then(Option::take)
                .unwrap_or_else(|| js.error("TypeError", "Invalid skill snapshot metadata")))
        }
    }
}

fn publish<J: Js>(js: J, revision: J::Value, (candidates, references): (&[J::Value], &[J::Value])) -> JsResult<J> {
    freeze(
        js,
        js.record(&[
            ("revision", revision),
            ("candidates", freeze(js, js.array(candidates)?)?),
            ("references", freeze(js, js.array(references)?)?),
        ])?,
    )
}

fn initial_bytes<J: Js>(js: J, revision: J::Value) -> JsResult<J> {
    let record = js.record(&[
        ("revision", revision),
        ("candidates", js.array(&[])?),
        ("references", js.array(&[])?),
    ])?;
    bytes(js, record).map(|bytes| js.number(bytes))
}

fn scalar<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    match js.type_of(&value) {
        Type::Undefined => Ok(js.null()),
        Type::String | Type::Boolean => Ok(value),
        Type::Number if js.numeric(&value).is_some_and(f64::is_finite) => Ok(value),
        _ => js.object(),
    }
}

fn keys<J: Js>(js: J, source: &J::Value) -> JsResult<J> {
    let own = js.call_static(&js.global_value("Reflect")?, "ownKeys", std::slice::from_ref(source))?;
    let keys: Vec<_> = js
        .elements(&own)?
        .into_iter()
        .map(|key| {
            if js.type_of(&key) == Type::String {
                key
            } else {
                js.null()
            }
        })
        .collect();
    js.array(&keys)
}

pub(super) fn bytes<J: Js>(js: J, value: J::Value) -> JsResult<J, f64> {
    let text = js.call_static(&js.global_value("JSON")?, "stringify", &[value])?;
    if js.is_undefined(&text) {
        return Err(js.error("TypeError", "skill catalog entry is not JSON serializable"));
    }
    let bytes = js.call_static(&js.new_instance("TextEncoder", &[])?, "encode", &[text])?;
    Ok(js.numeric(&js.get_static(&bytes, "byteLength")?).unwrap_or_default())
}
