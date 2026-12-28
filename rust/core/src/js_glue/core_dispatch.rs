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
    let dispatch: Dispatch<J> = match method {
        "embeddingFacade" | "coreSurface" | "compositionHelpers" | "hostHelpers" => {
            return facade_glue(js, method, &args);
        }
        "instanceGlue" => super::instance_glue::dispatch,
        "c1cPolicy" => return facade_glue(js, method, &args),
        "installCoreRuntime" => runtime_selection::install,
        "skillCatalog" => skill_catalog::create,
        "hookAdaptersFactory" => return hook_adapters::factory(js, js.get_static(&args, "0")?),
        "hookLifecycleFactory" => return hook_adapters::lifecycle::factory(js, js.get_static(&args, "0")?),
        "hookScopeFactory" => return hook_adapters::scope::factory(js, js.get_static(&args, "0")?),
        "historyHost" => history_host::dispatch,
        "compactionHost" => compactor::create,
        "memoryRecords" => memory_host::dispatch,
        "hostEffectsFactory" => return host_effects::factory(js),
        "historyImagesFactory" | "imageRetention" => return image_host::glue(js, method, &args),
        "sessionSealRun" => return session_seal::seal(js, &js.get_static(&args, "0")?, &js.get_static(&args, "1")?),
        "agentSessionFactory" => return session::factory(js, js.get_static(&args, "0")?),
        "memoryRender" => memory_render::render,
        "contextEstimator" => context_estimator::dispatch,
        "compactionCheckpoint" => compaction_checkpoint::dispatch,
        "compactionConfig" => compaction_config::capture,
        "isCapturedCompactionConfig" => compaction_config::is_captured,
        "skillDefinition" => skill_definition::dispatch,
        "skillRevision" => skill_revision::dispatch,
        "ledgerHost" => ledger::create,
        "historyJournal" => history_journal::dispatch,
        "validateHistoryEvent" => history_metadata::validate,
        "assistantToolIds" => assistant_ids::dispatch,
        "encodeToolPairing" => tool_pairing::encode,
        "compactablePrefix" => tool_pairing::prefix,
        "ledgerSupport" => ledger_support::dispatch,
        "ledgerUsage" => ledger_usage::dispatch,
        "terminalAccounting" => terminal::dispatch,
        "identityConflict" => return identity::conflict(js, &js.get_static(&args, "0")?),
        "observationPort" => observation_port::dispatch,
        _ => return family_glue(js, method, &args),
    };
    dispatch(js, &args)
}

type Dispatch<J> = fn(J, &<J as Js>::Value) -> JsResult<J>;

/// Families whose methods share one entry that also takes the name.
fn family_glue<J: Js>(js: J, method: &str, args: &J::Value) -> JsResult<J> {
    match method {
        "createCompositionOwner" | "captureTeamOptions" => composition::dispatch(js, method, args),
        method if method.starts_with("composition") => composition::dispatch(js, method, args),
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
        | "providerBridgeFactory" => internal::dispatch(js, method, args),
        "adapterDefaults"
        | "messageLeaf"
        | "busFlush"
        | "busHelpers"
        | "capabilityOperation"
        | "backgroundDrain"
        | "observationPrivacy"
        | "runtimeResources"
        | "retryPolicy"
        | "observationUsage" => core_leaf::dispatch(js, method, args),
        _ => runtime_glue(js, method, args),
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
    // A function pointer keeps the callee out of this function. V8 optimizes each part of it on its own.
    let dispatch: Dispatch<J> = match method {
        "runEffects" => super::run_effects::dispatch,
        "replyPacket" => super::reply_packet::encode,
        "runEventBuffer" => event_buffer::open,
        "streamConsumer" => event_buffer::consumer,
        "streamClosing" => event_buffer::closing,
        "streamTail" => event_buffer::tail,
        "streamDrain" => event_buffer::drain,
        "streamWindow" => event_buffer::window,
        "capabilityData" => super::capability_data::dispatch,
        "callConfigEquals" => super::call_config::equal,
        "httpAttribution" => super::attribution::dispatch,
        "assertNever" => super::primitives::assert_never,
        "diagnosticError" => super::diagnostic_error::dispatch,
        "releaseOnce" => return super::primitives::release_once(js, js.get_static(args, "0")?),
        "assertUsableApiKey" => super::api_key::require,
        "isNativeToolSchema" => return super::tool_schema::is_native(js, js.get_static(args, "0")?),
        "capabilityIdentity" => super::identity_error::dispatch,
        "waitForSettlement" => super::settlement::wait,
        "streamAdmission" => super::stream_admission::create,
        "idleTimer" => super::idle_timer::create,
        "projectBlockKinds" => super::block_projection::project,
        "observationExporter" => super::observation_exporter::create,
        "observationQueue" => super::observation_queue::create,
        "observationContext" => super::observation_context::dispatch,
        "observationProjection" => super::observation_projection::project,
        "newBusLogger" => bus_logger::create,
        "newBlockAssembler" => assembler::create,
        "installRegistryPlugin" => registry_plugin::install,
        "failover" => failover::dispatch,
        "retryAdapter" => retry_adapter::create,
        "modelAdapterStream" => model_stream::open,
        "modelAttemptStream" => attempt_stream::open,
        "newModelCallAttempts" => {
            return model_call::attempts::create(js, js.get_static(args, "0")?, js.get_static(args, "1")?);
        }
        "modelRegistry" => model_registry::dispatch,
        "registryRoutes" => registry_routes::invoke,
        "prepareRegistryCall" => registry_prepared::prepare,
        "modelMetadata" => model_metadata::dispatch,
        "modelCallUsage" => model_call::counters::dispatch,
        "modelCallSupport" => model_call::support::dispatch,
        "captureModelCall" => {
            return model_call::config::capture(js, js.get_static(args, "0")?, js.get_static(args, "1")?);
        }
        "newModelCall" => return model_call::handle(js, js.get_static(args, "0")?, js.get_static(args, "1")?),
        "newWeakMap" => return js.new_instance("WeakMap", &[]),
        "unsettledModelCall" => return model_call::snapshot(js, js.get_static(args, "0")?, js.get_static(args, "1")?),
        _ => return agent_state_glue(js, method, args),
    };
    dispatch(js, args)
}

fn agent_state_glue<J: Js>(js: J, method: &str, args: &J::Value) -> JsResult<J> {
    // A function pointer keeps the callee out of this function. V8 optimizes each part of it on its own.
    let dispatch: Dispatch<J> = match method {
        "agentControlName" => control_name,
        "sessionCall" => super::session::call::resolve,
        "sessionInput" => super::session_input::open,
        "sessionHooks" => super::session_hooks::dispatch,
        "sessionSkills" => super::session_skills::dispatch,
        "busConfig" => super::bus_config::dispatch,
        "projectAgentTrace" => super::agent_trace::project,
        "driveFinalRound" => super::final_round::drive,
        "driveTurnHook" => super::turn_hook::drive,
        "milestoneProjector" => super::milestones::open,
        "lifecycleRegistry" => super::hook_registry::dispatch,
        "contextOptimizer" => context_optimizer::create,
        "contextObservations" => context_observations::project,
        "surfaceCompaction" => surface_compaction::dispatch,
        "compactionSummary" => compaction_summary::run,
        "compactionWindows" => compaction_windows::dispatch,
        "skillProviderDefinition" => skill_provider_definition::dispatch,
        "skillTools" => skill_tools::dispatch,
        "skillCatalogDiscovery" => skill_catalog_discovery::collect,
        "skillCatalogEntries" => skill_catalog_entries::dispatch,
        "skillProviderSnapshot" => skill_provider_snapshot::dispatch,
        "historyValidation" => history_validation::dispatch,
        "normalizeToolPairing" => tool_pairing::normalize,
        "reportBudget" => super::report_budget::dispatch,
        "modelRound" => super::model_round::run,
        "compactionState" => super::compaction_state::create,
        "teamSignals" => super::signal_race::dispatch,
        "observationCompanions" => super::observation_companions::bridge,
        "constructionErrors" => super::construction_error::dispatch,
        "boundedCall" => super::bounded_call::dispatch,
        "platformAdapter" => super::platform_adapter::dispatch,
        "teamSlots" => super::team_slot_store::dispatch,
        "teamNotices" => super::team_notices::dispatch,
        "turnHelpers" => super::turn_helpers::dispatch,
        "weakSlots" => super::weak_slots::dispatch,
        "toolAdmission" => super::tool_admission::create,
        "startToolTimer" => super::tool_timer::start,
        "prepareDispatch" => super::dispatch_preparation::prepare,
        "integrationEvidence" => super::integration_evidence::dispatch,
        "outstandingInput" => super::outstanding_input::outstanding,
        "providerActivation" => super::provider_activation::dispatch,
        "numericCapabilities" => super::numeric_capabilities::resolve,
        "evidenceReduce" => super::evidence_reduce::reduce,
        "evidenceModelReducer" => super::evidence_reduce::model_reducer,
        "sessionRegistry" => super::weak_registry::session,
        "teamRegistry" => super::weak_registry::team,
        "waitRegistry" => super::weak_registry::waits,
        _ => return Err(js.error("TypeError", "Unknown Core JavaScript glue method")),
    };
    dispatch(js, args)
}
