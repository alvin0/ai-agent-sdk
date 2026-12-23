use super::{Js, JsResult, Type, schema};
use crate::tool::{
    definition::{INVALID_TOOL_MESSAGE, admit_tool},
    limits::INVALID_TOOL,
};

/// Reads own descriptors with the live `Object.getOwnPropertyDescriptor`. A
/// getter of the definition can replace it between two slots.
struct Own<J: Js> {
    js: J,
    source: J::Value,
}

impl<J: Js> Own<J> {
    fn slot(&self, key: &'static str) -> JsResult<J> {
        let js = self.js;
        // tool-admission.ts scalar and tool-definition-checks.ts own
        js.call_labeled(
            &js.get_object_static(&js.global()?, "Object")?,
            ("getOwnPropertyDescriptor", "Object.getOwnPropertyDescriptor"),
            &[self.source.clone(), js.string(key)],
        )
    }
}

/// The public error for a rejected definition, with a host failure as its cause.
pub(super) fn invalid<J: Js>(js: J, hooks: &J::Value, cause: Option<J::Value>) -> J::Error {
    let build = || {
        let mut args = vec![js.string(INVALID_TOOL_MESSAGE), js.string(INVALID_TOOL)];
        if let Some(cause) = cause {
            args.push(js.record_static(&[("cause", cause)])?);
        }
        js.construct(&js.get_object_static(hooks, "AgentSdkError")?, &args)
    };
    build().map_or_else(|error| error, |value| js.throw(value))
}

/// Capture one definition. A failure that is not already the public error becomes its cause.
pub(super) fn admit<J: Js>(js: J, source: J::Value, reflection: J::Value, hooks: J::Value) -> JsResult<J> {
    let error = match capture(js, source, reflection, &hooks) {
        Ok(tool) => return Ok(tool),
        Err(error) => js.caught(error)?,
    };
    let public = js.is_instance(&error, &js.get_object_static(&hooks, "AgentSdkError")?)?
        && js.equal(&js.get_static(&error, "code")?, &js.string(INVALID_TOOL));
    Err(if public {
        js.throw(error)
    } else {
        invalid(js, &hooks, Some(error))
    })
}

/// The callbacks and scalars of a definition in reading order, with one
/// descriptor fact for each. `schema_facts` checks the packed words.
struct Behavior<V> {
    methods: [V; 6],
    scalars: [V; 6],
    facts: [u32; 3],
}

const METHODS: [&str; 6] = [
    "execute",
    "parse",
    "render",
    "meta",
    "isConcurrencySafe",
    "experimentalProgramContext",
];
const SCALARS: [&str; 6] = [
    "timeoutMs",
    "maxOutputTokens",
    "budgetExempt",
    "awaitsPerson",
    "completionExempt",
    "omitResultValue",
];

fn capture<J: Js>(js: J, source: J::Value, reflection: J::Value, hooks: &J::Value) -> JsResult<J> {
    let captured = js.get_object_static(hooks, "captured")?;
    let arg = std::slice::from_ref(&source);
    if js.truthy(&js.call_static(&captured, "has", arg)?)
        && js.truthy(&js.call_static(hooks, "isGeneratedControl", arg)?)
    {
        return Ok(source);
    }
    if !matches!(js.type_of(&source), Type::Object | Type::Function) {
        return Err(invalid(js, hooks, None));
    }
    let own = Own {
        js,
        source: source.clone(),
    };
    let data = |key| {
        let slot = own.slot(key)?;
        let missing = js.is_undefined(&slot);
        if missing && key == "experimentalOutputSchema" {
            return Ok(js.undefined());
        }
        if missing || !js.has(&slot, "value")? {
            return Err(invalid(js, hooks, None));
        }
        js.get_object_static(&slot, "value")
    };
    let name = data("name")?;
    let description = data("description")?;
    let (Some(name_text), Some(description_text)) = (js.text(&name), js.text(&description)) else {
        return Err(invalid(js, hooks, None));
    };
    let parameters = data("parameters")?;
    let mut output = data("experimentalOutputSchema")?;
    let mut behavior = behavior(&own, hooks)?;
    let control = js.call_static(hooks, "isGeneratedControl", arg)?;
    let facts = Some((behavior.facts, hooks));
    let parameters = schema::capture(js, [parameters, js.undefined()], facts, &reflection)?;
    // Scalar validation comes last, after the optional output schema has been
    // copied and marked.
    if !js.is_undefined(&output) {
        output = schema::capture(js, [output, js.undefined()], None, &reflection)?;
        js.call_static(hooks, "markCapturedOutputSchema", std::slice::from_ref(&output))?;
    }
    let [duration, tokens, ..] = &mut behavior.scalars;
    let deadline = admit_tool(&name_text, &description_text, js.numeric(duration), js.numeric(tokens));
    if deadline < 0.0 {
        return Err(invalid(js, hooks, None));
    }
    *duration = if deadline == 0.0 {
        js.undefined()
    } else {
        js.number(deadline)
    };
    let tool = publish(js, [name, description, parameters, output], behavior)?;
    js.call_static(&captured, "add", std::slice::from_ref(&tool))?;
    if js.truthy(&control) {
        js.call_static(hooks, "markControl", &[tool])
    } else {
        Ok(tool)
    }
}

fn behavior<J: Js>(own: &Own<J>, hooks: &J::Value) -> JsResult<J, Behavior<J::Value>> {
    let js = own.js;
    let mut tags = [0_u8; 12];
    let (method_tags, scalar_tags) = tags.split_at_mut(METHODS.len());
    let mut methods = std::array::from_fn(|_| js.undefined());
    for ((key, value), tag) in METHODS.into_iter().zip(&mut methods).zip(method_tags) {
        // tool-admission.ts:15 permits inherited methods.
        let method = js.call_labeled(
            &js.get_object_static(&js.global()?, "Reflect")?,
            ("get", "Reflect.get"),
            &[own.source.clone(), js.string(key)],
        )?;
        *tag = match js.type_of(&method) {
            Type::Undefined => 1,
            Type::Function => 2,
            _ => 5,
        };
        if *tag == 2 {
            *value = js.call_static(hooks, "bindToolMethod", &[method, own.source.clone()])?;
        }
    }
    let mut scalars = std::array::from_fn(|_| js.undefined());
    for ((key, value), tag) in SCALARS.into_iter().zip(&mut scalars).zip(scalar_tags) {
        // A scalar reads the value before it checks for one.
        let slot = own.slot(key)?;
        *value = js.opt_get_static(&slot, "value")?;
        *tag = if js.is_undefined(&slot) {
            0
        } else if !js.has(&slot, "value")? {
            6
        } else {
            match js.type_of(value) {
                Type::Undefined => 1,
                Type::Boolean if js.truthy(value) => 3,
                Type::Number => 4,
                _ => 5,
            }
        };
    }
    let (words, _) = tags.as_chunks::<4>();
    let mut facts = [0; 3];
    for (fact, word) in facts.iter_mut().zip(words) {
        *fact = u32::from_le_bytes(*word);
    }
    Ok(Behavior {
        methods,
        scalars,
        facts,
    })
}

fn publish<J: Js>(
    js: J,
    [name, description, parameters, output]: [J::Value; 4],
    behavior: Behavior<J::Value>,
) -> JsResult<J> {
    let [execute, parse, render, meta, safe, context] = behavior.methods;
    let [timeout, tokens, exempt, person, complete, omit] = behavior.scalars;
    let fields: Vec<_> = [
        ("name", name),
        ("description", description),
        ("parameters", parameters),
        ("parse", parse),
        ("execute", execute),
        ("render", render),
        ("meta", meta),
        ("timeoutMs", timeout),
        ("isConcurrencySafe", safe),
        ("experimentalProgramContext", context),
        ("omitResultValue", omit),
        ("budgetExempt", exempt),
        ("awaitsPerson", person),
        ("completionExempt", complete),
        ("maxOutputTokens", tokens),
        ("experimentalOutputSchema", output),
    ]
    .into_iter()
    .filter(|(_, value)| !js.is_undefined(value))
    .collect();
    // tool-admission.ts:61
    js.call_labeled(
        &js.get_object_static(&js.global()?, "Object")?,
        ("freeze", "Object.freeze"),
        &[js.record_static(&fields)?],
    )
}
