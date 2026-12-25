use super::{Js, JsResult, encode, from_ref, hooks, worker_policy};

struct Inputs<V> {
    lead: V,
    template: V,
    factory: V,
    options_factory: V,
    inherit: V,
    options: V,
    hooks: V,
    registry: V,
    definition: V,
    base: V,
}
pub(in crate::js_glue::session) fn capture<J: Js>(
    js: J,
    [options, host, receiver, helpers]: [J::Value; 4],
) -> JsResult<J> {
    let i = inputs(js, &options, &host, &helpers)?;
    let plan = source(js, &i)?;
    let guards = js.get_static(&plan, "guards")?;
    let compute = if js.truthy(&guards) {
        js.variadic(&plan, |js, binding, _| js.get_static(&binding, "guards"))?
    } else {
        let shared = js.record_static(&[("lead", i.options), ("common", i.hooks.clone())])?;
        js.variadic(&shared, |js, shared, args| {
            let [lead, common] = js.read_slots(&shared, ["lead", "common"])?;
            let worker = args.first().cloned().unwrap_or_else(|| js.undefined());
            hooks::guards(js, [lead, common, worker])
        })?
    };
    let fields = js.record_static(&[
        ("host", host),
        ("receiver", receiver),
        ("base", i.base),
        ("lead", i.lead.clone()),
        ("workerTemplate", i.template.clone()),
        ("workerFactory", i.factory),
        ("workerSessionOptionsFactory", i.options_factory),
        ("inheritLeadTools", i.inherit),
        ("guards", compute),
        ("lifecycleHooks", i.hooks),
        ("registry", i.registry),
        ("leadInstructions", js.get_static(&i.lead, "instructions")?),
        ("workerInstructions", js.opt_get_static(&i.template, "instructions")?),
    ])?;
    js.call_static(&helpers, "copyLayers", &[plan, fields])
}
fn source<J: Js>(js: J, i: &Inputs<J::Value>) -> JsResult<J> {
    let present = |v| js.boolean(!js.is_undefined(v));
    let overlay = if js.is_undefined(&i.options_factory) {
        overlay_facts(
            js,
            [
                js.string("template"),
                i.inherit.clone(),
                i.lead.clone(),
                i.base.clone(),
                js.record_static(&[("definition", i.definition.clone())])?,
                js.undefined(),
                js.undefined(),
            ],
        )?
    } else {
        js.undefined()
    };
    let facts = js.record_static(&[
        ("staticOverlay", overlay),
        ("optionsFactory", present(&i.options_factory)),
        ("factory", present(&i.factory)),
        ("template", present(&i.template)),
        ("leadOptions", present(&i.options)),
        ("common", present(&i.hooks)),
        ("inherit", hooks::limit(js, i.inherit.clone())?),
        ("same", js.boolean(js.equal(&i.definition, &i.lead))),
        (
            "frozen",
            js.call_static(&js.global_value("Object")?, "isFrozen", from_ref(&i.lead))?,
        ),
        ("code", present(&js.get_static(&i.lead, "experimentalCodeMode")?)),
        (
            "skills",
            js.opt_get_static(&js.get_static(&i.lead, "skills")?, "length")?,
        ),
    ])?;
    worker_policy(js, "teamPortWorkerSource", &encode(js, facts)?)
}
pub(in crate::js_glue::session) fn overlay_facts<J: Js>(
    js: J,
    [source, inherit, definition, config, template, entries, overlay]: [J::Value; 7],
) -> JsResult<J> {
    let compaction = if js.nullish(&template) {
        js.undefined()
    } else {
        js.get_static(&js.get_static(&template, "definition")?, "compaction")?
    };
    js.record_static(&[
        ("source", source),
        ("overlay", overlay),
        ("inherit", hooks::limit(js, inherit)?),
        (
            "keys",
            js.call_static(&js.global_value("Reflect")?, "ownKeys", from_ref(&config))?,
        ),
        (
            "compactionMatches",
            js.boolean(js.equal(&js.get_static(&config, "compaction")?, &compaction)),
        ),
        ("tools", js.boolean(!js.is_undefined(&js.get_static(&config, "tools")?))),
        (
            "frozen",
            js.call_static(&js.global_value("Object")?, "isFrozen", from_ref(&definition))?,
        ),
        (
            "ownId",
            js.call_static(
                &js.global_value("Object")?,
                "hasOwn",
                &[definition.clone(), js.string("id")],
            )?,
        ),
        (
            "toolCount",
            js.opt_get_static(&js.get_static(&definition, "tools")?, "length")?,
        ),
        (
            "overrides",
            if js.nullish(&entries) {
                js.undefined()
            } else {
                overrides(js, &entries, &compaction)?
            },
        ),
    ])
}

/// For each option the factory returned: its name, whether it has a value, and
/// whether it repeats the compaction of the template.
fn overrides<J: Js>(js: J, entries: &J::Value, compaction: &J::Value) -> JsResult<J> {
    let mut facts = Vec::new();
    for entry in js.elements(entries)? {
        let [key, value] = js.read_slots(&entry, ["0", "1"])?;
        let given = js.boolean(!js.is_undefined(&value));
        facts.push(js.array(&[key, given, js.boolean(js.equal(&value, compaction))])?);
    }
    js.array(&facts)
}

impl<J: Js> super::Setup<J> {
    pub(super) fn begin(&self) -> JsResult<J> {
        let js = self.live.team.js;
        let begin = js.get_static(&self.port, "beginWorkerSetup")?;
        js.invoke(
            &begin,
            &self.port,
            &[
                self.member.clone(),
                self.live.host("runStamp", &[])?,
                self.get("source")?,
                self.get("leadInstructions")?,
                self.get("workerInstructions")?,
            ],
        )
    }
    fn drive_facts(&self, agent: &J::Value) -> JsResult<J> {
        let js = self.live.team.js;
        let [definition, options] = js.read_slots(agent, ["definition", "options"])?;
        let [output, skills, mode, native, instructions] = js.read_slots(
            &definition,
            ["outputFormat", "skills", "mode", "nativeTools", "instructions"],
        )?;
        let [extra, observation] = js.read_slots(&options, ["skills", "observation"])?;
        let noop = js.get_static(&self.live.team.host, "NOOP_OBSERVATION_PORT")?;
        let silent = js.is_undefined(&self.live.get("reportWorker")?) && js.is_undefined(&self.live.get("reportWake")?);
        js.record_static(&[
            ("format", js.opt_get_static(&output, "type")?),
            ("skills", js.get_static(&skills, "length")?),
            ("extra", js.opt_get_static(&extra, "length")?),
            ("mode", mode),
            ("native", js.get_static(&native, "length")?),
            ("instructions", js.get_static(&instructions, "length")?),
            ("noop", js.boolean(js.equal(&observation, &noop))),
            ("timeout", js.boolean(!js.is_undefined(&self.timeout))),
            ("visitor", js.boolean(!silent)),
        ])
    }
    pub(super) fn finish(
        &self,
        cmd: &J::Value,
        prepared: Option<&super::Prepared<J::Value>>,
        outcome: J::Value,
    ) -> JsResult<J> {
        let js = self.live.team.js;
        let drive = match prepared {
            Some(p) => self.drive_facts(&p.agent)?,
            None => js.undefined(),
        };
        let id = js.get_static(cmd, "id")?;
        let finish = js.get_static(&self.port, "finishWorkerSetup")?;
        let packet = js.record_static(&[
            ("member", self.member.clone()),
            ("id", id),
            ("stamp", self.live.host("runStamp", &[])?),
            ("outcome", outcome),
            ("drive", drive),
        ])?;
        js.invoke(&finish, &self.port, &[packet])
    }
}

fn inputs<J: Js>(js: J, options: &J::Value, host: &J::Value, helpers: &J::Value) -> JsResult<J, Inputs<J::Value>> {
    let [
        lead,
        template,
        factory,
        options_factory,
        inherit,
        options,
        hooks,
        registry,
        worker,
    ] = js.read_slots(
        options,
        [
            "lead",
            "workerTemplate",
            "workerFactory",
            "workerSessionOptionsFactory",
            "inheritLeadTools",
            "leadSessionOptions",
            "lifecycleHooks",
            "registry",
            "workerSessionOptions",
        ],
    )?;
    let definition = js.get_static(host, "definition")?;
    let base = js.call_static(helpers, "copyLayers", &[worker])?;
    Ok(Inputs {
        lead,
        template,
        factory,
        options_factory,
        inherit,
        options,
        hooks,
        registry,
        definition,
        base,
    })
}
