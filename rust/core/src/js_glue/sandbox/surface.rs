//! Universal sandbox facades: approval tokens, policy resolution and the
//! in-process path fence. Policy decisions stay in the portable dispatcher,
//! reached through the package's `call` hook.
use super::{Js, JsResult, freeze, promise};
use crate::js_glue::{Type, callback::bind_callback};

struct Surface<J: Js> {
    js: J,
    hooks: J::Value,
}

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: J::Value) -> Option<JsResult<J>> {
    let at = |index: &str| js.get(args, index);
    let surface = Surface { js, hooks };
    let result = match method {
        "approveEscalation" => at("0").and_then(|grant| surface.approve(&grant)),
        "isApproval" => at("0").and_then(|value| surface.is_approval(&value).map(|known| js.boolean(known))),
        "approvalSpent" => at("0").and_then(|value| surface.spent(&value)),
        "requireApproval" => (|| surface.require(at("0")?, at("1")?))(),
        "resolvePolicy" => (|| surface.resolve(&at("0")?, &at("1")?))(),
        "narrowPolicy" => (|| surface.narrow(at("0")?, at("1")?))(),
        "confiningPolicy" => at("0").and_then(|policy| {
            let confined = surface.hook("isConfinedMode", &[js.get(&policy, "mode")?])?;
            Ok(if js.truthy(&confined) { policy } else { js.undefined() })
        }),
        "createFence" => (|| fence(surface, at("0")?, at("1")?, at("2")?))(),
        _ => return None,
    };
    Some(result)
}

impl<J: Js> Surface<J> {
    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, name, args)
    }

    fn approvals(&self) -> JsResult<J> {
        self.js.get(&self.hooks, "approvals")
    }

    fn approve(&self, grant: &J::Value) -> JsResult<J> {
        let js = self.js;
        let entries = js.get(grant, "entries")?;
        let entries = if js.nullish(&entries) {
            js.undefined()
        } else {
            let copy = js.function(move |[entry, _, _]| {
                let entry = js.record(&[("path", js.get(&entry, "path")?), ("access", js.get(&entry, "access")?)])?;
                freeze_shallow(js, entry)
            })?;
            js.call(&entries, "map", &[copy])?
        };
        let approval = js.object()?;
        js.spread(&approval, grant.clone())?;
        js.set(&approval, "approved", &js.boolean(true))?;
        if !js.is_undefined(&entries) {
            js.set(&approval, "entries", &freeze_shallow(js, entries)?)?;
        }
        let approval = freeze_shallow(js, approval)?;
        let token = js.record(&[("spent", js.boolean(false))])?;
        js.call(&self.approvals()?, "set", &[approval.clone(), token])?;
        Ok(approval)
    }

    fn is_approval(&self, value: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        if !matches!(js.type_of(value), Type::Object) {
            return Ok(false);
        }
        let known = js.call(&self.approvals()?, "has", std::slice::from_ref(value))?;
        Ok(js.truthy(&known))
    }

    fn spent(&self, approval: &J::Value) -> JsResult<J> {
        let js = self.js;
        let token = js.call(&self.approvals()?, "get", std::slice::from_ref(approval))?;
        if js.nullish(&token) {
            return Ok(js.boolean(false));
        }
        let spent = js.get(&token, "spent")?;
        Ok(if js.nullish(&spent) { js.boolean(false) } else { spent })
    }

    fn require(&self, value: J::Value, now: J::Value) -> JsResult<J> {
        let js = self.js;
        let now = if js.is_undefined(&now) {
            js.call(&js.global_value("Date")?, "now", &[])?
        } else {
            now
        };
        let approval = if self.is_approval(&value)? {
            value
        } else {
            js.undefined()
        };
        let token = if js.is_undefined(&approval) {
            js.undefined()
        } else {
            js.call(&self.approvals()?, "get", std::slice::from_ref(&approval))?
        };
        let field = |key| {
            if js.is_undefined(&approval) {
                Ok(js.undefined())
            } else {
                js.get(&approval, key)
            }
        };
        let expires = field("expiresAt")?;
        let number_text = |value: J::Value| -> JsResult<J> {
            let number = js.global_call("Number", &[value])?;
            js.global_call("String", &[number])
        };
        let expires = if js.is_undefined(&expires) {
            js.null()
        } else {
            number_text(expires)?
        };
        let present = !js.is_undefined(&token);
        let spent = if present {
            js.get(&token, "spent")?
        } else {
            js.undefined()
        };
        let spent = if js.nullish(&spent) { js.boolean(false) } else { spent };
        let scope = field("scope")?;
        let scope = if js.nullish(&scope) { js.null() } else { scope };
        let consume = self.hook(
            "call",
            &[
                js.string("approval"),
                js.boolean(present),
                expires,
                number_text(now)?,
                spent,
                scope,
            ],
        )?;
        if js.truthy(&consume) && present {
            js.set(&token, "spent", &js.boolean(true))?;
        }
        Ok(approval)
    }

    fn mode_input(&self, value: J::Value) -> JsResult<J> {
        self.hook("modeInput", &[value])
    }

    fn entries(&self, entries: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.nullish(&entries) {
            return Ok(js.undefined());
        }
        let copy = js.function(move |[entry, _, _]| {
            js.record(&[("path", js.get(&entry, "path")?), ("access", js.get(&entry, "access")?)])
        })?;
        js.call(&entries, "map", &[copy])
    }

    fn resolve(&self, request: &J::Value, defaults: &J::Value) -> JsResult<J> {
        let js = self.js;
        let approval = js.get(request, "approval")?;
        let approval = if js.is_undefined(&approval) {
            approval
        } else {
            self.require(approval, js.undefined())?
        };
        let approved_network = if js.is_undefined(&approval) {
            js.undefined()
        } else {
            js.get(&approval, "network")?
        };
        let network = |source: &J::Value| -> JsResult<J> {
            if js.nullish(&approved_network) {
                self.mode_input(js.get(source, "network")?)
            } else {
                Ok(js.undefined())
            }
        };
        let session_mode = self.mode_input(js.get(request, "sessionMode")?)?;
        let input = js.record(&[
            ("sessionMode", session_mode.clone()),
            ("mode", self.mode_input(js.get(request, "mode")?)?),
            ("cwd", js.get(request, "cwd")?),
            ("entries", self.entries(js.get(request, "entries")?)?),
            ("network", network(request)?),
            ("sessionId", js.get(request, "sessionId")?),
        ])?;
        let mode = if js.nullish(&session_mode) {
            self.mode_input(js.get(defaults, "mode")?)?
        } else {
            js.undefined()
        };
        let config = js.record(&[
            ("mode", mode),
            ("workspaceRoot", js.get(defaults, "workspaceRoot")?),
            ("entries", self.entries(js.get(defaults, "entries")?)?),
            ("baseline", js.get(defaults, "baseline")?),
            ("network", network(defaults)?),
        ])?;
        let mut args = vec![js.string("resolveSandboxPolicy"), input, config];
        if !js.is_undefined(&approval) {
            args.push(js.record(&[
                ("mode", js.get(&approval, "mode")?),
                ("network", approved_network.clone()),
                ("entries", js.get(&approval, "entries")?),
            ])?);
        }
        let resolved = self.hook("call", &args)?;
        freeze(js, resolved)
    }

    fn narrow(&self, policy: J::Value, mode: J::Value) -> JsResult<J> {
        let js = self.js;
        let current = self.hook("modeFact", &[js.get(&policy, "mode")?])?;
        let narrows = self.hook(
            "call",
            &[
                js.string("narrowPolicyMode"),
                js.record(&[("mode", current)])?,
                self.hook("modeFact", std::slice::from_ref(&mode))?,
            ],
        )?;
        if !js.truthy(&narrows) {
            return Ok(policy);
        }
        let narrowed = js.object()?;
        js.spread(&narrowed, policy)?;
        js.set(&narrowed, "mode", &mode)?;
        freeze_shallow(js, narrowed)
    }
}

fn freeze_shallow<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

/// The fence shares one state record between its methods. Layers are
/// canonicalized once, concurrently, on first use.
fn fence<J: Js>(surface: Surface<J>, policy: J::Value, resolver: J::Value, options: J::Value) -> JsResult<J> {
    let js = surface.js;
    let layers = surface.hook("grantLayers", &[policy.clone(), options.clone()])?;
    let writable = surface.hook("call", &[js.string("layerWritableRoots"), layers.clone()])?;
    let state = js.record(&[
        ("hooks", surface.hooks.clone()),
        ("policy", policy),
        ("resolver", resolver),
        ("options", options),
        ("layers", layers),
        ("writable", writable.clone()),
        ("canonical", js.undefined()),
    ])?;
    let method = |name: &'static str| {
        bind_callback(js, &state, move |[state, path, _]| match name {
            "isWritable" => permits(js, state, path, "write"),
            "isReadable" => permits(js, state, path, "read"),
            "assertWritable" => assert_writable(js, state, path),
            _ => {
                let target = canonicalize(js, &state, path)?;
                let check = bind_callback(js, &state, move |[state, target, _]| aliased(js, state, target))?;
                js.call(&target, "then", &[check])
            }
        })
    };
    let fence = js.record(&[
        ("writableRoots", freeze_shallow(js, writable)?),
        ("isWritable", method("isWritable")?),
        ("isReadable", method("isReadable")?),
        ("assertWritable", method("assertWritable")?),
        ("isAliased", method("isAliased")?),
    ])?;
    freeze_shallow(js, fence)
}

fn call<J: Js>(js: J, state: &J::Value, args: &[J::Value]) -> JsResult<J> {
    js.call(&js.get(state, "hooks")?, "call", args)
}

fn canonicalize<J: Js>(js: J, state: &J::Value, path: J::Value) -> JsResult<J> {
    let state = state.clone();
    promise(js, |job| async move {
        let resolver = js.get(&state, "resolver")?;
        let mut step = call(js, &state, &[js.string("canonicalStart"), path])?;
        loop {
            let kind = js.text(&js.get(&step, "kind")?).unwrap_or_default();
            if kind == "done" {
                return js.get(&step, "path");
            }
            let target = js.get(&step, "path")?;
            let pending = if kind == "readLink" {
                js.opt_call(&resolver, "readLink", &[target])
            } else {
                js.call(&resolver, &kind, &[target])
            };
            let response = job.wait_result(pending).await?;
            step = call(js, &state, &[js.string("canonicalAdvance"), step, response])?;
        }
    })
}

fn layers_once<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let cached = js.get(state, "canonical")?;
    if !js.is_undefined(&cached) {
        return Ok(cached);
    }
    let layers = js.elements(&js.get(state, "layers")?)?;
    let pending = layers
        .into_iter()
        .map(|layer| {
            let state = state.clone();
            promise(js, |job| async move {
                let path = job
                    .wait_result(canonicalize(js, &state, js.get(&layer, "path")?))
                    .await?;
                let copy = js.object()?;
                js.spread(&copy, layer)?;
                js.set(&copy, "path", &path)?;
                Ok(copy)
            })
        })
        .collect::<JsResult<J, Vec<_>>>()?;
    let all = js.call(&js.global_value("Promise")?, "all", &[js.array(&pending)?])?;
    js.set(state, "canonical", &all)?;
    Ok(all)
}

fn aliased<J: Js>(js: J, state: J::Value, target: J::Value) -> JsResult<J> {
    promise(js, |job| async move {
        let resolver = js.get(&state, "resolver")?;
        if js.is_undefined(&js.get(&resolver, "hardLinkCount")?) {
            return Ok(js.boolean(false));
        }
        let count = match job.wait_result(js.call(&resolver, "hardLinkCount", &[target])).await {
            Ok(count) => count,
            Err(_) => return Ok(js.boolean(false)),
        };
        call(
            js,
            &state,
            &[js.string("fenceAliased"), js.global_call("Number", &[count])?],
        )
    })
}

fn permits<J: Js>(js: J, state: J::Value, path: J::Value, want: &'static str) -> JsResult<J> {
    promise(js, |job| async move {
        let target = canonicalize(js, &state, path)?;
        let layers = layers_once(js, &state)?;
        let both = js.call(&js.global_value("Promise")?, "all", &[js.array(&[target, layers])?])?;
        let both = job.wait_result(Ok(both)).await?;
        let target = js.get(&both, "0")?;
        let policy = js.get(&state, "policy")?;
        let decision = call(
            js,
            &state,
            &[
                js.string("fenceAccess"),
                target.clone(),
                js.get(&both, "1")?,
                js.get(&policy, "baseline")?,
                js.string(want),
                js.get(&js.get(&state, "options")?, "allowAliasedWrites")?,
            ],
        )?;
        match js.text(&decision).as_deref() {
            Some("check-alias") => {
                let linked = job.wait_result(aliased(js, state, target)).await?;
                Ok(js.boolean(!js.truthy(&linked)))
            }
            Some("allow") => Ok(js.boolean(true)),
            _ => Ok(js.boolean(false)),
        }
    })
}

fn assert_writable<J: Js>(js: J, state: J::Value, path: J::Value) -> JsResult<J> {
    promise(js, |job| async move {
        let allowed = job
            .wait_result(permits(js, state.clone(), path.clone(), "write"))
            .await?;
        if js.truthy(&allowed) {
            return Ok(js.undefined());
        }
        let hooks = js.get(&state, "hooks")?;
        let roots = js.call(&js.global_value("Array")?, "from", &[js.get(&state, "writable")?])?;
        let error = js.construct(
            &js.get(&hooks, "SandboxDeniedError")?,
            &[
                js.call(&hooks, "normalizePath", &[path])?,
                js.get(&js.get(&state, "policy")?, "mode")?,
                roots,
            ],
        )?;
        Err(js.throw(error))
    })
}
