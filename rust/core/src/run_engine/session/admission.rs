use super::{
    AgentRun, Fault, JsonSession, Route, RunEvents, Start, StreamDelivery, TraceDetails, WireFault, commands,
    runtime_memory_port, source_catalog,
};
use crate::{
    model::Message,
    run_engine::{Step, report::Ledger},
};

impl JsonSession {
    pub(super) fn append_overlay(base: &mut String, overlay: Option<&str>) {
        if let Some(extra) = overlay {
            base.push_str("\n\n");
            base.push_str(extra);
        }
    }

    pub fn admits_mode([deep, interactive, basic]: [bool; 3], [user_input, deep_tools]: [bool; 2]) -> bool {
        basic || (deep_tools && (deep || (interactive && user_input)))
    }

    /// The session supplies a rendered skill catalog or its plain instructions.
    /// An explicit overlay retains its separator even if either part is empty.
    pub fn compose_system(
        mut base: String,
        (mode, can_ask): (&str, bool),
        commentary: &str,
        overlay: Option<&str>,
    ) -> Result<String, WireFault> {
        Self::append_overlay(&mut base, overlay);
        if !base.is_empty() {
            base.push_str("\n\n");
        }
        base.push_str(&crate::mode::instructions(mode, can_ask));
        if commentary == "auto" {
            return Ok(base);
        }
        Ok(crate::agent_loop::content::with_commentary(
            &base,
            Some(commentary),
            false,
        ))
    }

    /// Validate the capture before reading the next group of caller options.
    /// Session and direct-turn admission use the same defaults as execution.
    pub fn admit_run_guards(packet: &str) -> bool {
        serde_json::from_str::<crate::run_engine::loop_guard::Limits>(packet)
            .is_ok_and(crate::run_engine::loop_guard::Limits::valid)
    }

    pub(super) fn check_admission(&self) -> Result<(), WireFault> {
        self.check_lifecycle_idle()?;
        if self.next_effect == u32::MAX {
            return Err(WireFault::Run(Fault::IdExhausted));
        }
        if self.active.is_some() || self.compaction.is_some() {
            return Err(WireFault::Run(Fault::AlreadyStarted));
        }
        Ok(())
    }

    pub(super) fn stream_delivery(
        &self,
        queue: Option<RunEvents>,
        (trace_id, span_id): (&str, Option<String>),
        (route, details): (Option<&Route>, TraceDetails),
    ) -> Result<Option<StreamDelivery>, WireFault> {
        queue
            .map(|queue| {
                let span = span_id.ok_or(Fault::InvalidConfig)?;
                let model = route.map_or(&self.config.model, |route| &route.model);
                StreamDelivery::new(
                    queue,
                    (trace_id.to_owned(), span),
                    (model.clone(), self.config.max_turns, self.config.mode),
                    details,
                )
            })
            .transpose()
            .map_err(WireFault::Run)
    }

    pub(super) fn prepare_memory_binding(
        &self,
        setup: Option<commands::MemoryBinding>,
    ) -> Result<Option<super::runtime_memory::Binding>, WireFault> {
        let Some(setup) = setup else { return Ok(None) };
        if self.memory_binding.is_some() || self.memory.is_none() {
            return Err(WireFault::Run(Fault::InvalidMemory));
        }
        setup
            .config
            .capture(&setup.agent_id, &setup.conversation_id)
            .map(Some)
            .map_err(WireFault::Run)
    }

    /// The replay state of another provider stays out of a run's requests.
    fn replays_elsewhere(&self, provider: &str) -> bool {
        self.history.iter().any(|message| {
            message.role == "assistant"
                && message.extra.get("source").is_some_and(|source| {
                    source.get("replayState").is_some()
                        && source.get("provider").and_then(serde_json::Value::as_str) != Some(provider)
                })
        })
    }

    pub(super) fn prepare_started_run(
        &mut self,
        input: &mut Start,
        turn: u32,
        observed: bool,
    ) -> Result<AgentRun, WireFault> {
        let mut run = self.new_run(
            std::mem::take(&mut input.trace_id),
            (turn, observed, input.structured_output),
            (input.route.take(), input.projected_tools.take()),
        )?;
        self.prepare_run(
            &mut run,
            (
                input.structured_output,
                input.native_tools,
                input.tools_disabled,
                input.validate_output,
            ),
            (&input.stamp, &input.run_id),
        )?;
        run.ledger = Ledger::new(self.config.ledger_limits);
        if let Some(stop) = input.usage_stop.take() {
            stop.apply(&mut run);
        }
        if let Some(host) = &mut input.model_host {
            host.projected = self.config.project_inputs || self.replays_elsewhere(&run.config.provider);
        }
        run.programs = input
            .programs
            .take()
            .map(|programs| {
                crate::run_engine::program::Runtime::new(programs.for_session(&run.tool_catalog), input.run_id.clone())
                    .map(Box::new)
            })
            .transpose()
            .map_err(WireFault::Run)?;
        if let Some(programs) = &run.programs {
            programs.restrict(&mut run.tool_catalog);
        }
        run.refresh.request = input.capture_request_catalog;
        run.owned_signal = input.owned_signal;
        run.injected.awaited = self.terminal_only.is_some();
        run.injected.consumer = input.listens || run.injected.awaited;
        run.injected.late = false;
        run.opened.cut_off = input.aborted.is_some();
        run.resolve_program_contexts = input.resolve_program_contexts;
        run.request_limit = input.request_limit.take();
        run.request_images = self.log.image_requests(self.config.images.as_ref())?;
        run.strict_input = std::mem::take(&mut input.strict_input);
        run.maintenance = self.maintenance.take();
        if let Some(state) = &mut run.maintenance {
            let key = input.pressure.take().filter(|_| {
                self.config.caller_history.is_none()
                    && self.config.caller_memory.is_none()
                    && self.lifecycle.is_none()
                    && run.config.provider == self.config.provider
                    && run.config.model == self.config.model
                    && !input.native_tools
                    && !run.refresh.request
            });
            state.pressure_window.start(key);
        }
        run.hide_calls(self.log.hidden_calls());
        Ok(run)
    }

    pub(super) fn start_owned_effects(
        &mut self,
        (run, runtime_memory, observer): (
            &mut AgentRun,
            &mut super::runtime_memory_port::Run,
            Option<&mut super::observe::Run>,
        ),
        (message, memory_binding): (
            Option<std::sync::Arc<crate::model::Message>>,
            Option<&super::runtime_memory::Binding>,
        ),
        input: &mut super::Start,
    ) -> Result<(Step, Option<Box<source_catalog::Pending>>), WireFault> {
        if let Some(direct) = input.direct_program.take() {
            run.history = std::mem::take(&mut self.history);
            return direct.schedule(run).map(|step| (step, None)).map_err(WireFault::Run);
        }
        let lifecycle = input.lifecycle_delivery.take();
        if let Some((host, delivery)) = self.lifecycle.as_mut().zip(lifecycle.as_ref()) {
            let mut work = host.start_work((&input.run_id, &delivery.conversation_id));
            work.standalone = self.terminal_only.is_some();
            run.lifecycle = Some(work);
        }
        let prompts = lifecycle.as_ref().map_or(0, |delivery| delivery.prompt_waves);
        let events = crate::run_engine::lifecycle_hooks::work::accept_start_context(run, lifecycle, &input.run_id);
        if let Some(observer) = observer {
            observer.admission(run, prompts);
        }
        let result = self.admit_run_effects((run, runtime_memory), (message, memory_binding), input);
        if result.is_err() {
            self.retain_lifecycle_work(run.lifecycle.take());
        }
        let (mut step, pending_tool_sources) = result?;
        step.opening_events = events.len();
        step.events.splice(..0, events);
        Ok((step, pending_tool_sources))
    }

    pub(super) fn admit_run_effects(
        &mut self,
        (run, runtime_memory): (&mut AgentRun, &mut runtime_memory_port::Run),
        (message, new_binding): (Option<std::sync::Arc<Message>>, Option<&super::runtime_memory::Binding>),
        input: &Start,
    ) -> Result<(Step, Option<Box<source_catalog::Pending>>), WireFault> {
        if let Some(binding) = new_binding.or(self.memory_binding.as_ref()) {
            let storage = self.memory.as_ref().ok_or(WireFault::Run(Fault::InvalidMemory))?;
            let max_items = storage.read(|memory| Ok(memory.persistence_items()))?;
            let start = runtime_memory_port::Admission {
                message,
                prepares_sources: input.prepare_tool_sources,
                tools_disabled: input.tools_disabled,
            };
            let effect = runtime_memory.load_effect(run, (binding, max_items), start)?;
            run.history = std::mem::take(&mut self.history);
            Ok((effect, None))
        } else {
            self.start_with_sources(
                (run, message),
                (input.prepare_tool_sources, input.tools_disabled),
                &input.stamp,
            )
        }
    }

    pub(super) fn admit_start(
        &self,
        input: &mut Start,
        queue: Option<RunEvents>,
    ) -> Result<(Option<StreamDelivery>, Option<std::sync::Arc<Message>>), WireFault> {
        self.check_admission()?;
        input.admit_sources().map_err(WireFault::Run)?;
        if input.request_limit.as_ref().is_some_and(|limit| !limit.valid()) {
            return Err(WireFault::Run(Fault::InvalidConfig));
        }
        let stream = self.stream_delivery(
            queue,
            (&input.trace_id, input.span_id.take()),
            (input.route.as_ref(), std::mem::take(&mut input.trace_details)),
        )?;
        let message = input
            .input
            .take()
            .map(|message| message.into_message(&input.run_id, self.log.next_entry()))
            .transpose()
            .map_err(WireFault::Run)?;
        Ok((stream, message))
    }
}

#[cfg(test)]
mod tests {
    use super::{Fault, JsonSession, WireFault};
    use serde_json::{Value, json};

    #[test]
    fn a_rejected_start_does_not_capture_the_caller_store() -> Result<(), Box<dyn std::error::Error>> {
        let at = "2026-01-01T00:00:00Z";
        let mut session = JsonSession::new(
            &json!({
                "provider":"offline","model":"gpt-6-luna","maxParallel":2,"tools":[],
                "initializedAt":at,
                "memory":{
                    "autoCaptureObjective":false,"maxInjectedChars":256,"maxItems":5,
                    "maxItemChars":100,"maxStoredChars":1000,
                },
            })
            .to_string(),
        )?;
        let start = |limit: Value| {
            json!({
                "input":"question","runId":"run","traceId":"0123456789abcdef0123456789abcdef",
                "route":{"provider":"offline","model":"gpt-6-luna"},
                "requestLimit":limit,
                "stamp":{"at":at,"monotonicMs":1},
                "memoryBinding":{
                    "agentId":"agent","conversationId":"conversation",
                    "config":{"bindingId":"binding","requirement":"required","scope":{"kind":"fixed","key":"test"}},
                },
            })
            .to_string()
        };
        assert!(matches!(
            session.start(&start(
                json!({"bytes":0,"standard":2,"process":2,"finalAnswer":2,"forcedFinal":2})
            )),
            Err(WireFault::Run(Fault::InvalidConfig))
        ));
        let begun: Value = serde_json::from_str(&session.start(&start(Value::Null))?)?;
        assert_eq!(begun.pointer("/step/effects/0/action"), Some(&json!("load")));
        assert_eq!(begun.pointer("/step/effects/0/key"), Some(&json!("test")));
        Ok(())
    }
}

#[cfg(test)]
mod admission_tests {
    use super::JsonSession;

    #[test]
    fn guard_capture_and_run_share_defaults() {
        for (packet, valid) in [
            ("{}", true),
            (r#"{"repeats":2}"#, false),
            (r#"{"repeatWarning":2,"repeats":2}"#, true),
            (r#"{"cycles":1}"#, false),
            (r#"{"cycles":2}"#, true),
            (r#"{"errors":0}"#, false),
            (r#"{"maximumCycleLength":9007199254740992}"#, false),
            (r#"{"repeatWarning":1.5}"#, false),
            (r#"{"bad":5}"#, false),
        ] {
            assert_eq!(JsonSession::admit_run_guards(packet), valid, "{packet}");
        }
    }

    #[test]
    fn mode_access_requires_available_capabilities() {
        for cases in 0..4 {
            let capabilities = [cases & 1 != 0, cases & 2 != 0];
            assert!(JsonSession::admits_mode([false, false, true], capabilities));
            assert_eq!(JsonSession::admits_mode([true, false, false], capabilities), cases >= 2);
            assert_eq!(JsonSession::admits_mode([false, true, false], capabilities), cases == 3);
            assert!(!JsonSession::admits_mode([false, false, false], capabilities));
        }
    }

    #[test]
    fn system_assembly_preserves_empty_overlay_and_commentary() -> Result<(), super::WireFault> {
        let mode = crate::mode::instructions("basic", false);
        for (overlay, prefix) in [(None, ""), (Some(""), "\n\n\n\n"), (Some("lead"), "\n\nlead\n\n")] {
            let text = JsonSession::compose_system(String::new(), ("basic", false), "auto", overlay)?;
            assert_eq!(text, format!("{prefix}{mode}"));
        }
        let text = JsonSession::compose_system("task".to_owned(), ("basic", false), "off", None)?;
        assert!(text.starts_with(&format!("task\n\n{mode}\n\nDo not emit progress commentary")));
        Ok(())
    }
}
