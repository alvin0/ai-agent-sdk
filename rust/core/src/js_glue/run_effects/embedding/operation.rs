//! One invocation owns the scheduler maps and observation until the operation
//! lease settles. The host owns cancellation and the lazy adapter receiver.
use super::{Js, JsResult};
use crate::js_glue::{promise::promise, run_effects::live::invoke};

pub(super) fn execute<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let ports = at("2")?;
    let decoder = at("3")?;
    let signal = at("4")?;
    let one = js.truthy(&at("5")?);
    let get = |k| js.get_static(&ports, k);
    let call = |key, values: &[J::Value]| invoke(js, (&decoder, &ports), key, values);
    let expected = at("6")?;
    let options = get("options")?;
    js.set_static(
        &ports,
        "expected",
        &if js.nullish(&expected) {
            js.get_static(&options, "expectedSpace")?
        } else {
            expected
        },
    )?;
    let items = call("captureEmbeddingItems", &[at("7")?])?;
    initialize(js, &ports, &decoder, items)?;
    let config = if js.is_undefined(&signal) {
        js.record_static(&[])?
    } else {
        js.record_static(&[("signal", signal)])?
    };
    let pending = call("drive", &[config, ports.clone()]);
    promise(js, move |scope| async move {
        let result = match scope.wait_result(pending).await {
            Ok(value) => value,
            Err(error) => {
                let original = js.caught(error)?;
                js.set_static(&ports, "error", &original)?;
                if let Err(secondary) = super::end(js, &ports, true) {
                    js.caught(secondary)?;
                }
                return Err(js.throw(original));
            }
        };
        js.set_static(&ports, "result", &result)?;
        super::end(js, &ports, false)?;
        let vectors = js.get_static(&result, "vectors")?;
        let field = if one {
            ("embedding", js.get_static(&vectors, "0")?)
        } else {
            ("embeddings", js.freeze_object(vectors)?)
        };
        js.freeze_object(js.record_static(&[
            field,
            ("space", js.get_static(&result, "space")?),
            ("profile", js.get_static(&result, "profile")?),
            ("usage", js.get_static(&result, "usage")?),
            ("warnings", js.get_static(&result, "warnings")?),
        ])?)
    })
}

fn initialize<J: Js>(js: J, ports: &J::Value, decoder: &J::Value, items: J::Value) -> JsResult<J, ()> {
    let get = |k| js.get_static(ports, k);
    let call = |key, values: &[J::Value]| invoke(js, (decoder, ports), key, values);
    let count = js.get_static(&items, "length")?;
    let spend = call("embeddingState", &[])?;
    let facts = js.record_static(&[
        ("route", get("provider")?),
        ("model", get("model")?),
        ("purpose", get("purpose")?),
        ("itemCount", count.clone()),
    ])?;
    let observer = call(
        "beginEmbeddingCallObservation",
        &[facts, get("dependencies")?, spend.clone()],
    )?;
    for (key, value) in [
        ("items", items.clone()),
        ("pending", items),
        ("spend", spend),
        ("observer", observer),
        ("cacheHits", js.number(0.)),
        ("attempts", js.array(&[])?),
        ("cached", js.new_instance("Array", &[count])?),
        ("keys", js.new_instance("Map", &[])?),
        ("batches", js.new_instance("Map", &[])?),
        ("writes", js.new_instance("Map", &[])?),
    ] {
        js.set_static(ports, key, &value)?;
    }
    Ok(())
}
