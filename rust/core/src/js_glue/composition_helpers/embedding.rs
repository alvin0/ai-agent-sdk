//! Embedding handle options captured once through policy, and the cache key, read and write
//! steps that treat every store fault as a miss.

use super::super::{
    Js, JsResult, Type,
    callback::bind_callback,
    host_helpers::type_name,
    promise::{adopt, promise},
};
use super::{freeze, policy};

fn value_type<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    Ok(js.string(if js.type_of(value) == Type::Null {
        "null"
    } else {
        type_name(js, value)?
    }))
}

/// `new EmbeddingError(message, CONFIGURATION_INVALID)`.
pub(super) fn configuration_error<J: Js>(js: J, hooks: &J::Value, message: J::Value) -> JsResult<J> {
    let code = js.get(&js.get(hooks, "EMBEDDING_ERROR_CODES")?, "CONFIGURATION_INVALID")?;
    js.construct(&js.get(hooks, "EmbeddingError")?, &[message, code])
}

/// A frozen snapshot of the handle options, with each field read the number of times policy asks.
pub(super) fn handle_options<J: Js>(js: J, hooks: &J::Value, value: J::Value) -> JsResult<J> {
    let snapshot = js.object()?;
    let kind = value_type(js, &value)?;
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("source", value),
        ("snapshot", snapshot.clone()),
    ])?;
    let effect = bind_callback(js, &state, move |[state, kind, payload]| {
        option_fact(js, &state, &js.text(&kind).unwrap_or_default(), payload)
    })?;
    let rehydrate = bind_callback(js, hooks, move |[hooks, fault, _]| {
        configuration_error(js, &hooks, js.get(&fault, "message")?)
    })?;
    policy(js, hooks, ("embeddingHandleOptions", kind), (effect, Some(rehydrate)))?;
    freeze(js, snapshot)
}

fn option_fact<J: Js>(js: J, state: &J::Value, kind: &str, payload: J::Value) -> JsResult<J> {
    let source = js.get(state, "source")?;
    let snapshot = js.get(state, "snapshot")?;
    let key = || js.text(&payload).unwrap_or_default();
    match kind {
        "fallback" => {
            let fallback = js.get(&source, "fallback")?;
            js.set(state, "fallback", &fallback)?;
            value_type(js, &fallback)
        }
        "required" => {
            js.set(&snapshot, &key(), &js.get(&source, &key())?)?;
            let value = js.get(&snapshot, &key())?;
            Ok(if js.type_of(&value) == Type::String {
                js.get(&snapshot, &key())?
            } else {
                js.boolean(false)
            })
        }
        "optional" => {
            if js.is_undefined(&js.get(&source, &key())?) {
                return Ok(js.string("absent"));
            }
            let value = js.get(&source, &key())?;
            js.set(&snapshot, &key(), &value)?;
            value_type(js, &value)
        }
        "clone" => {
            let copy = js.object()?;
            js.spread(&copy, js.get(&snapshot, &key())?)?;
            js.set(&snapshot, &key(), &freeze(js, copy)?)?;
            Ok(js.null())
        }
        "compatibilityIdentity" => {
            if js.is_undefined(&js.get(&source, "compatibilityIdentity")?) {
                return js.object();
            }
            let result = js.get(&source, "compatibilityIdentity")?;
            js.set(&snapshot, "compatibilityIdentity", &result)?;
            let value = if js.type_of(&result) == Type::String {
                result
            } else {
                js.boolean(false)
            };
            js.record(&[("value", value)])
        }
        "fallbackArray" => Ok(js.boolean(js.is_array(&js.get(state, "fallback")?)?)),
        "cloneFallback" => clone_fallback(js, state, &snapshot),
        _ => Ok(js.null()),
    }
}

/// Each fallback entry must be an object; each is copied and frozen.
fn clone_fallback<J: Js>(js: J, state: &J::Value, snapshot: &J::Value) -> JsResult<J> {
    let check = bind_callback(js, &js.get(state, "hooks")?, move |[hooks, entry, _]| {
        if js.type_of(&entry) != Type::Object {
            let message = js.string("each `fallback` entry must be an object");
            return Err(js.throw(configuration_error(js, &hooks, message)?));
        }
        let copy = js.object()?;
        js.spread(&copy, entry)?;
        freeze(js, copy)
    })?;
    let entries = js.call(&js.get(state, "fallback")?, "map", &[check])?;
    js.set(snapshot, "fallback", &freeze(js, entries)?)?;
    Ok(js.null())
}

/// The cache key fields for one input, resolved like an `async` function.
pub(super) fn cache_key<J: Js>(js: J, hooks: &J::Value, input: J::Value) -> JsResult<J> {
    adopt(js, || {
        let mut fields = Vec::new();
        for key in ["profile", "purpose", "scope", "contentParts"] {
            fields.push((key, js.get(&input, key)?));
        }
        let state = js.record(&fields)?;
        let purpose = js.get(&state, "purpose")?;
        let effect = bind_callback(js, &state, move |[state, kind, payload]| {
            key_field(js, &state, &js.text(&kind).unwrap_or_default(), payload)
        })?;
        policy(js, hooks, ("embeddingCacheKeyFields", purpose), (effect, None))
    })
}

fn key_field<J: Js>(js: J, state: &J::Value, kind: &str, payload: J::Value) -> JsResult<J> {
    let profile = js.get(state, "profile")?;
    match kind {
        "recipe" => js.get(&profile, &js.text(&payload).unwrap_or_default()),
        "post" => {
            js.set(state, "post", &js.get(&profile, "postProcessing")?)?;
            Ok(js.null())
        }
        "prefix" => {
            let post = js.get(state, "post")?;
            let mut fields = vec![js.get(state, "scope")?];
            for key in ["modelIdentity", "modelRevision", "profileRevision"] {
                fields.push(js.get(&profile, key)?);
            }
            fields.push(js.global_call("String", &[js.get(&profile, "dimensions")?])?);
            fields.push(js.opt_get(&post, "kind")?);
            fields.push(js.opt_get(&post, "revision")?);
            js.array(&fields)
        }
        _ => {
            let pair = js.function(move |[part, _, _]| js.array(&[js.get(&part, "type")?, js.get(&part, "text")?]))?;
            let pairs = js.call(
                &js.global_value("Array")?,
                "from",
                &[js.get(state, "contentParts")?, pair],
            )?;
            js.call(&pairs, "flat", &[])
        }
    }
}

/// A cached vector for this space and extent, or `undefined` for a miss or any store fault.
pub(super) fn cache_read<J: Js>(
    js: J,
    hooks: &J::Value,
    [cache, key, space, dimensions]: [J::Value; 4],
) -> JsResult<J> {
    let hooks = hooks.clone();
    promise(js, move |scope| async move {
        let read = async {
            let store = js.get(&cache, "store")?;
            let entry = scope.wait_result(js.call(&store, "get", &[key])).await?;
            if js.type_of(&entry) != Type::Object {
                return Ok(js.undefined());
            }
            let stored = js.get(&entry, "space")?;
            if js.type_of(&stored) != Type::String {
                return Ok(js.undefined());
            }
            let same = js.call(&hooks, "sameEmbeddingSpace", &[stored, space.clone()])?;
            if !js.truthy(&same) {
                return Ok(js.undefined());
            }
            cached_vector(js, &hooks, &entry, (space, dimensions))
        };
        match read.await {
            Ok(value) => Ok(value),
            Err(error) => {
                js.caught(error)?;
                Ok(js.undefined())
            }
        }
    })
}

fn cached_vector<J: Js>(
    js: J,
    hooks: &J::Value,
    entry: &J::Value,
    (space, dimensions): (J::Value, J::Value),
) -> JsResult<J> {
    let value = js.get(entry, "values")?;
    let runtime = js.call(hooks, "requireEmbeddingRuntime", &[])?;
    if !js.is_array(&value)?
        || !js.truthy(&js.call(
            &runtime,
            "embeddingCacheExtent",
            &[js.get(&value, "length")?, dimensions],
        )?)
    {
        return Ok(js.undefined());
    }
    let mut snapshot = Vec::new();
    for item in js.elements(&value)? {
        let number = if js.type_of(&item) == Type::Number {
            item
        } else {
            js.number(f64::NAN)
        };
        let finite = js.numeric(&number).is_some_and(f64::is_finite);
        snapshot.push(number);
        if !finite {
            break;
        }
    }
    let snapshot = js.array(&snapshot)?;
    let values = js.call(
        &js.global_value("Float64Array")?,
        "from",
        std::slice::from_ref(&snapshot),
    )?;
    if !js.nullish(&js.call(&runtime, "embeddingInvalidValue", &[values])?) {
        return Ok(js.undefined());
    }
    freeze(js, js.record(&[("space", space), ("values", freeze(js, snapshot)?)])?)
}

/// Stores a frozen copy of the entry; a store fault cannot change the provider result.
pub(super) fn cache_write<J: Js>(js: J, [cache, key, entry]: [J::Value; 3]) -> JsResult<J> {
    promise(js, move |scope| async move {
        let write = async {
            let store = js.get(&cache, "store")?;
            let values = js.call(&js.global_value("Array")?, "from", &[js.get(&entry, "values")?])?;
            let copy = freeze(
                js,
                js.record(&[("space", js.get(&entry, "space")?), ("values", freeze(js, values)?)])?,
            )?;
            scope.wait_result(js.call(&store, "set", &[key, copy])).await
        };
        if let Err(error) = write.await {
            js.caught(error)?;
        }
        Ok(js.undefined())
    })
}
