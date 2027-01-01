use super::{Js, JsResult, Scope, bind_callback, call_value, freeze, promise};
use crate::js_glue::{callback::callback_with, sync_policy};
use crate::node::skill_fs::file::{FileCatalog, FileReference, published_fields};
use std::slice::from_ref;

pub(super) fn create<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let provider = js.call(&hooks, "fileSystemSkills", &[options])?;
    let list = bind_callback(js, &provider, move |[provider, query, _]| {
        promise(js, |scope| async move {
            let lookup = lookup(js, &query)?;
            let items = call_value(js, &scope, "skillFs.plugin.list", || {
                js.call(&provider, "list", &[lookup])
            })
            .await?;
            let candidates = js
                .elements(&items)?
                .iter()
                .map(|item| runtime_candidate(js, item))
                .collect::<JsResult<J, Vec<_>>>()?;
            let candidates = freeze(js, &js.array(&candidates)?)?;
            let serialized = sync_policy::encode(js, js.stringify(candidates.clone())?)?;
            let revision = crate::node::skill_fs::catalog_revision(serialized.as_str().unwrap_or_default());
            let result = js.record(&[("revision", js.string(&revision)), ("candidates", candidates)])?;
            freeze(js, &result)
        })
    })?;
    let load = bind_callback(js, &provider, move |[provider, reference, query]| {
        promise(js, |scope| async move {
            let candidate = resolve(js, &scope, &provider, (&reference, &query)).await?;
            if js.is_undefined(&candidate) {
                return Ok(js.undefined());
            }
            let lookup = lookup(js, &query)?;
            call_value(js, &scope, "skillFs.plugin.load", || {
                js.call(&provider, "load", &[candidate, lookup])
            })
            .await
        })
    })?;
    let resource = callback_with(js, &provider, move |js, provider, args| {
        let reference = args.first().cloned().unwrap_or_else(|| js.undefined());
        let path = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        let query = args.get(2).cloned().unwrap_or_else(|| js.undefined());
        promise(js, |scope| async move {
            let candidate = resolve(js, &scope, &provider, (&reference, &query)).await?;
            if js.is_undefined(&candidate) || js.is_undefined(&js.get(&provider, "readResource")?) {
                return Ok(js.undefined());
            }
            let lookup = lookup(js, &query)?;
            call_value(js, &scope, "skillFs.plugin.resource", || {
                js.call(&provider, "readResource", &[candidate, path.clone(), lookup])
            })
            .await
        })
    })?;
    let definition = js.record(&[
        ("id", js.get(&provider, "id")?),
        ("list", list),
        ("load", load),
        ("readResource", resource),
    ])?;
    js.call(&hooks, "defineSkillProviderPlugin", &[definition])
}

fn runtime_candidate<J: Js>(js: J, candidate: &J::Value) -> JsResult<J> {
    let result = js.object()?;
    for key in published_fields() {
        let value = js.get(candidate, key)?;
        if key == "locator" && !js.is_undefined(&value) {
            let locator = js.stringify(js.get(candidate, key)?)?;
            if js.is_undefined(&locator) {
                return Err(js.error("TypeError", "filesystem skill locator must be JSON serializable"));
            }
            js.set(&result, key, &js.parse(locator)?)?;
        } else if !matches!(key, "whenToUse" | "locator") || !js.is_undefined(&value) {
            js.set(&result, key, &value)?;
        }
    }
    freeze(js, &result)
}

fn lookup<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    let result = js.object()?;
    for key in ["cwd", "signal", "allowedSkillIds"] {
        let value = js.get(input, key)?;
        if key == "signal" || !js.is_undefined(&value) {
            js.set(&result, key, &value)?;
        }
    }
    Ok(result)
}

async fn resolve<J: Js>(
    js: J,
    scope: &Scope<J>,
    provider: &J::Value,
    (reference, query): (&J::Value, &J::Value),
) -> JsResult<J> {
    let owner = js.text(&js.get(reference, "provider")?);
    let provider_id = js.text(&js.get(provider, "id")?);
    if !owner
        .zip(provider_id)
        .is_some_and(|(owner, id)| FileReference::same_owner(&owner, &id))
    {
        return Ok(js.undefined());
    }
    let lookup = lookup(js, query)?;
    let id = js.get(reference, "id")?;
    js.set(&lookup, "allowedSkillIds", &js.array(from_ref(&id))?)?;
    let candidates = call_value(js, scope, "skillFs.plugin.reference", || {
        js.call(provider, "list", &[lookup])
    })
    .await?;
    let items = js.elements(&candidates)?;
    let found = FileCatalog::select(&items, |candidate| {
        let Some(current) = identity(js, candidate)? else {
            return Ok::<_, J::Error>(None);
        };
        Ok(identity(js, reference)?.map(|saved| (std::borrow::Cow::Owned(current), std::borrow::Cow::Owned(saved))))
    })?;
    Ok(found.cloned().unwrap_or_else(|| js.undefined()))
}

fn identity<J: Js>(js: J, source: &J::Value) -> JsResult<J, Option<serde_json::Value>> {
    let input = js.record(&[
        ("id", js.get(source, "id")?),
        ("source", js.get(source, "source")?),
        ("provider", js.get(source, "provider")?),
        ("locator", js.get(source, "locator")?),
    ])?;
    match sync_policy::encode(js, input) {
        Ok(data) => Ok(Some(data)),
        Err(error) => {
            js.caught(error)?;
            Ok(None)
        }
    }
}
