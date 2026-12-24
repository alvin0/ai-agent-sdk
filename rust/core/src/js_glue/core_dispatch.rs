use super::{
    Js, JsResult, assembler, assistant_ids, attempt_stream, bus_logger, compaction_checkpoint, compaction_config,
    compaction_summary, compaction_windows, compactor, composition, context_estimator, context_observations,
    context_optimizer, core_leaf, definition_host, event_buffer, failover, history_host, history_journal,
    history_metadata, history_validation, hook_adapters, host_effects, identity, image_host, internal, ledger,
    ledger_support, ledger_usage, memory_host, memory_render, model_call, model_metadata, model_registry, model_stream,
    observation_port, registry_plugin, registry_prepared, registry_routes, retry_adapter, runtime_selection, session,
    session_seal, skill_catalog, skill_catalog_discovery, skill_catalog_entries, skill_definition,
    skill_provider_definition, skill_provider_snapshot, skill_revision, skill_tools, surface_compaction, terminal,
    tool_pairing,
};

pub fn core_glue<J: Js>(js: J, method: &str, args: J::Value) -> JsResult<J> {
    match method {
        "toolFlow" => super::tool_flow::install(js),
        "descriptorGraph" => super::descriptor_graph::dispatch(js, &args),
        "freezeGraph" => super::deep_freeze::freeze(js, js.get_static(&args, "0")?),
        "detachedSnapshot" => super::graph_snapshot::detach(js, &args),
        "unexpectedAgentEffect" => {
            let kind = js.text(&js.get_static(&args, "0")?).unwrap_or_default();
            Err(js.error("Error", &format!("Unexpected Rust effect '{kind}'")))
        }
        "publishedMemory" => super::session_memory::published(js, &args),
        "traceIndexReleased" => Err(js.error("Error", "Trace index has been released")),
        "missingToolCallback" => Err(js.error("Error", "Tool task completed without invoking its callback")),
        "compositionAgentAuthor" => composition::author::author(js, &args),
        "definitionHost" => definition_host::dispatch(js, &args),
        "sessionMemory" => super::session_memory::dispatch(js, &args),
        _ => general(js, method, args),
    }
}

// Keep authoring independent of cold compilation of the other SDK families.
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn general<J: Js>(js: J, method: &str, args: J::Value) -> JsResult<J> {
    match method {
        "embeddingFacade" | "coreSurface" | "compositionHelpers" | "hostHelpers" => facade_glue(js, method, &args),
        "instanceGlue" => super::instance_glue::dispatch(js, &args),
        "c1cPolicy" => facade_glue(js, method, &args),
        "installCoreRuntime" => runtime_selection::install(js, &args),
        "skillCatalog" => skill_catalog::create(js, &args),
        "hookAdaptersFactory" => hook_adapters::factory(js, js.get_static(&args, "0")?),
        "hookLifecycleFactory" => hook_adapters::lifecycle::factory(js, js.get_static(&args, "0")?),
        "hookScopeFactory" => hook_adapters::scope::factory(js, js.get_static(&args, "0")?),
        "historyHost" => history_host::dispatch(js, &args),
        "compactionHost" => compactor::create(js, &args),
        "memoryRecords" => memory_host::dispatch(js, &args),
        "hostEffectsFactory" => host_effects::factory(js),
        "historyImagesFactory" | "imageRetention" => image_host::glue(js, method, &args),
        "sessionSealRun" => session_seal::seal(js, &js.get_static(&args, "0")?, &js.get_static(&args, "1")?),
        "agentSessionFactory" => session::factory(js, js.get_static(&args, "0")?),
        "memoryRender" => memory_render::render(js, &args),
        "contextEstimator" => context_estimator::dispatch(js, &args),
        "compactionCheckpoint" => compaction_checkpoint::dispatch(js, &args),
        "compactionConfig" => compaction_config::capture(js, &args),
        "isCapturedCompactionConfig" => compaction_config::is_captured(js, &args),
        "skillDefinition" => skill_definition::dispatch(js, &args),
        "skillRevision" => skill_revision::dispatch(js, &args),
        "ledgerHost" => ledger::create(js, &args),
        "historyJournal" => history_journal::dispatch(js, &args),
        "validateHistoryEvent" => history_metadata::validate(js, &args),
        "assistantToolIds" => assistant_ids::dispatch(js, &args),
        "encodeToolPairing" => tool_pairing::encode(js, &args),
        "compactablePrefix" => tool_pairing::prefix(js, &args),
        "ledgerSupport" => ledger_support::dispatch(js, &args),
        "ledgerUsage" => ledger_usage::dispatch(js, &args),
        "terminalAccounting" => terminal::dispatch(js, &args),
        "identityConflict" => identity::conflict(js, &js.get_static(&args, "0")?),
        "observationPort" => observation_port::dispatch(js, &args),
        "createCompositionOwner" | "captureTeamOptions" => composition::dispatch(js, method, &args),
        method if method.starts_with("composition") => composition::dispatch(js, method, &args),
        "contextSections"
        | "sessionSetup"
        | "sessionFlow"
        | "managedFlow"
        | "sessionOptions"
        | "sessionRuntimeBinding"
        | "embeddingValidation"
        | "jsonData"
        | "programWaits"
        | "sessionRunOptions"
        | "iterateRustTask"
        | "providerBridgeFactory" => internal::dispatch(js, method, &args),
        "adapterDefaults"
        | "messageLeaf"
        | "busFlush"
        | "busHelpers"
        | "capabilityOperation"
        | "backgroundDrain"
        | "observationPrivacy"
        | "runtimeResources"
        | "retryPolicy"
        | "observationUsage" => core_leaf::dispatch(js, method, &args),
        _ => runtime_glue(js, method, &args),
    }
}

/// Generated facade families that read their action from `args[0]`.
fn facade_glue<J: Js>(js: J, method: &str, args: &J::Value) -> JsResult<J> {
    match method {
        "c1cPolicy" => super::c1c_policy::dispatch(js, args),
        "embeddingFacade" => super::embedding_facade::dispatch(js, args),
        "coreSurface" => super::core_surface::dispatch(js, args),
        "hostHelpers" => super::host_helpers::dispatch(js, args),
        _ => super::composition_helpers::dispatch(js, args),
    }
}

fn control_name<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    use crate::agent_mode::control_names::{is_mode_control, is_top_level_control};

    let operation = js.get_static(args, "0")?;
    let check = if js.equal(&operation, &js.string("topLevel")) {
        is_top_level_control
    } else if js.equal(&operation, &js.string("mode")) {
        is_mode_control
    } else {
        return Err(js.error("TypeError", "Unknown agent control name check"));
    };
    let name = js.get_static(args, "1")?;
    Ok(js.boolean(js.text(&name).is_some_and(|name| check(&name))))
}

fn runtime_glue<J: Js>(js: J, method: &str, args: &J::Value) -> JsResult<J> {
    match method {
        "runEffects" => super::run_effects::dispatch(js, args),
        "replyPacket" => super::reply_packet::encode(js, args),
        "runEventBuffer" => event_buffer::open(js, args),
        "streamConsumer" => event_buffer::consumer(js, args),
        "streamClosing" => event_buffer::closing(js, args),
        "streamTail" => event_buffer::tail(js, args),
        "streamDrain" => event_buffer::drain(js, args),
        "streamWindow" => event_buffer::window(js, args),
        "capabilityData" => super::capability_data::dispatch(js, args),
        "callConfigEquals" => super::call_config::equal(js, args),
        "httpAttribution" => super::attribution::dispatch(js, args),
        "assertNever" => super::primitives::assert_never(js, args),
        "diagnosticError" => super::diagnostic_error::dispatch(js, args),
        "releaseOnce" => super::primitives::release_once(js, js.get_static(args, "0")?),
        "assertUsableApiKey" => super::api_key::require(js, args),
        "isNativeToolSchema" => super::tool_schema::is_native(js, js.get_static(args, "0")?),
        "capabilityIdentity" => super::identity_error::dispatch(js, args),
        "waitForSettlement" => super::settlement::wait(js, args),
        "streamAdmission" => super::stream_admission::create(js, args),
        "idleTimer" => super::idle_timer::create(js, args),
        "projectBlockKinds" => super::block_projection::project(js, args),
        "observationExporter" => super::observation_exporter::create(js, args),
        "observationQueue" => super::observation_queue::create(js, args),
        "observationContext" => super::observation_context::dispatch(js, args),
        "observationProjection" => super::observation_projection::project(js, args),
        "newBusLogger" => bus_logger::create(js, args),
        "newBlockAssembler" => assembler::create(js, args),
        "installRegistryPlugin" => registry_plugin::install(js, args),
        "failover" => failover::dispatch(js, args),
        "retryAdapter" => retry_adapter::create(js, args),
        "modelAdapterStream" => model_stream::open(js, args),
        "modelAttemptStream" => attempt_stream::open(js, args),
        "newModelCallAttempts" => {
            model_call::attempts::create(js, js.get_static(args, "0")?, js.get_static(args, "1")?)
        }
        "modelRegistry" => model_registry::dispatch(js, args),
        "registryRoutes" => registry_routes::invoke(js, args),
        "prepareRegistryCall" => registry_prepared::prepare(js, args),
        "modelMetadata" => model_metadata::dispatch(js, args),
        "modelCallUsage" => model_call::counters::dispatch(js, args),
        "modelCallSupport" => model_call::support::dispatch(js, args),
        "captureModelCall" => model_call::config::capture(js, js.get_static(args, "0")?, js.get_static(args, "1")?),
        "newModelCall" => model_call::handle(js, js.get_static(args, "0")?, js.get_static(args, "1")?),
        "newWeakMap" => js.new_instance("WeakMap", &[]),
        "unsettledModelCall" => model_call::snapshot(js, js.get_static(args, "0")?, js.get_static(args, "1")?),
        _ => agent_state_glue(js, method, args),
    }
}

fn agent_state_glue<J: Js>(js: J, method: &str, args: &J::Value) -> JsResult<J> {
    match method {
        "agentControlName" => control_name(js, args),
        "sessionCall" => super::session::call::resolve(js, args),
        "sessionInput" => super::session_input::open(js, args),
        "sessionHooks" => super::session_hooks::dispatch(js, args),
        "sessionSkills" => super::session_skills::dispatch(js, args),
        "busConfig" => super::bus_config::dispatch(js, args),
        "projectAgentTrace" => super::agent_trace::project(js, args),
        "driveFinalRound" => super::final_round::drive(js, args),
        "driveTurnHook" => super::turn_hook::drive(js, args),
        "milestoneProjector" => super::milestones::open(js, args),
        "lifecycleRegistry" => super::hook_registry::dispatch(js, args),
        "contextOptimizer" => context_optimizer::create(js, args),
        "contextObservations" => context_observations::project(js, args),
        "surfaceCompaction" => surface_compaction::dispatch(js, args),
        "compactionSummary" => compaction_summary::run(js, args),
        "compactionWindows" => compaction_windows::dispatch(js, args),
        "skillProviderDefinition" => skill_provider_definition::dispatch(js, args),
        "skillTools" => skill_tools::dispatch(js, args),
        "skillCatalogDiscovery" => skill_catalog_discovery::collect(js, args),
        "skillCatalogEntries" => skill_catalog_entries::dispatch(js, args),
        "skillProviderSnapshot" => skill_provider_snapshot::dispatch(js, args),
        "historyValidation" => history_validation::dispatch(js, args),
        "normalizeToolPairing" => tool_pairing::normalize(js, args),
        "reportBudget" => super::report_budget::dispatch(js, args),
        "modelRound" => super::model_round::run(js, args),
        "compactionState" => super::compaction_state::create(js, args),
        "teamSignals" => super::signal_race::dispatch(js, args),
        "observationCompanions" => super::observation_companions::bridge(js, args),
        "constructionErrors" => super::construction_error::dispatch(js, args),
        "boundedCall" => super::bounded_call::dispatch(js, args),
        "platformAdapter" => super::platform_adapter::dispatch(js, args),
        "teamSlots" => super::team_slot_store::dispatch(js, args),
        "teamNotices" => super::team_notices::dispatch(js, args),
        "turnHelpers" => super::turn_helpers::dispatch(js, args),
        "weakSlots" => super::weak_slots::dispatch(js, args),
        "toolAdmission" => super::tool_admission::create(js, args),
        "startToolTimer" => super::tool_timer::start(js, args),
        "prepareDispatch" => super::dispatch_preparation::prepare(js, args),
        "integrationEvidence" => super::integration_evidence::dispatch(js, args),
        "outstandingInput" => super::outstanding_input::outstanding(js, args),
        "providerActivation" => super::provider_activation::dispatch(js, args),
        "numericCapabilities" => super::numeric_capabilities::resolve(js, args),
        "evidenceReduce" => super::evidence_reduce::reduce(js, args),
        "evidenceModelReducer" => super::evidence_reduce::model_reducer(js, args),
        "sessionRegistry" => super::weak_registry::session(js, args),
        "teamRegistry" => super::weak_registry::team(js, args),
        "waitRegistry" => super::weak_registry::waits(js, args),
        _ => Err(js.error("TypeError", "Unknown Core JavaScript glue method")),
    }
}
