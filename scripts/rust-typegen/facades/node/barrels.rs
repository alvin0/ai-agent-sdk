use crate::facades::{
    Binding::{Type, Value},
    Module, link,
};

pub(super) fn auth_node_index(module: &mut Module) {
    module.module_docs(&["Node environment credentials; Codex filesystem auth is explicit on `/codex`."]);
    link(module, true, &[], "./env.ts");
}

pub(super) fn auth_node_http2(module: &mut Module) {
    module.module_docs(&["Node HTTP/2 transport: a `fetch` that multiplexes concurrent requests on shared sessions."]);
    link(
        module,
        true,
        &[
            Value("createNodeHttp2Fetch"),
            Type("NodeHttp2Fetch"),
            Type("NodeHttp2FetchOptions"),
        ],
        "./http2/fetch.ts",
    );
}

pub(super) fn hooks_node_index(module: &mut Module) {
    link(
        module,
        true,
        &[Value("commandHook"), Type("CommandHookOptions")],
        "./command.ts",
    );
    link(module, true, &[Value("httpHook"), Type("HttpHookOptions")], "./http.ts");
    link(
        module,
        true,
        &[Value("loadHooksSettings"), Type("LoadHooksSettingsOptions")],
        "./settings.ts",
    );
    link(
        module,
        true,
        &[Value("HookHandlerError"), Type("HookDiagnostic")],
        "./protocol.ts",
    );
}

pub(super) fn instructions_node_index(module: &mut Module) {
    module.module_docs(&["Node-only filesystem-backed AGENTS.md context section."]);
    link(
        module,
        true,
        &[
            Value("createProjectInstructionsSection"),
            Type("ProjectInstructionsSection"),
        ],
        "./section.ts",
    );
    link(
        module,
        true,
        &[
            Value("DEFAULT_FILE_NAMES"),
            Value("DEFAULT_INTRO"),
            Value("DEFAULT_MAX_BYTES"),
            Value("DEFAULT_MAX_NESTED_DIRS"),
            Value("DEFAULT_MAX_TRACKED_SCOPES"),
            Value("DEFAULT_PROJECT_ROOT_MARKERS"),
            Value("DEFAULT_RETRACTION"),
            Value("DEFAULT_SECTION_ID"),
            Value("defaultFilePathFromTouch"),
            Type("InstructionToolTouch"),
            Type("ProjectInstructionsOptions"),
        ],
        "./config.ts",
    );
    link(
        module,
        true,
        &[
            Value("ancestorChain"),
            Value("byDepthThenPath"),
            Value("descendantDirsBetween"),
            Value("findProjectRoot"),
            Type("LoadedInstructionFile"),
        ],
        "./discovery.ts",
    );
    link(
        module,
        true,
        &[
            Value("dedupeByContent"),
            Value("renderInstructions"),
            Type("RenderedInstructions"),
        ],
        "./render.ts",
    );
}

pub(super) fn skill_filesystem_index(module: &mut Module) {
    module.module_docs(&["Node-only filesystem-backed Agent Skills capability."]);
    link(
        module,
        true,
        &[
            Value("discoverFileSystemSkills"),
            Value("fileSystemSkills"),
            Type("FileSystemSkillIoEvent"),
            Type("FileSystemSkillIoPhase"),
            Type("FileSystemSkillRoot"),
            Type("FileSystemSkillsOptions"),
        ],
        "./provider/filesystem-provider.ts",
    );
    link(
        module,
        true,
        &[Value("fileSystemSkillProviderPlugin")],
        "./provider/plugin.ts",
    );
}

pub(super) fn sandbox_node_index(module: &mut Module) {
    link(module, true, &[Value("localSandbox")], "./local.ts");
    link(module, true, &[Type("LocalSandboxOptions")], "./local-options.ts");
    link(
        module,
        true,
        &[Value("checkSandboxDependencies"), Value("sandboxUnavailableReason")],
        "./doctor.ts",
    );
    link(module, true, &[Type("SandboxDependencyReport")], "./doctor.ts");
    link(
        module,
        true,
        &[
            Value("BASELINE_ENV_NAMES"),
            Value("confinedEnv"),
            Value("insideSandbox"),
            Value("isSecretEnvName"),
            Value("SANDBOX_ENV_VAR"),
            Value("SANDBOX_MODE_ENV_VAR"),
            Value("sandboxEnv"),
        ],
        "./env.ts",
    );
    link(module, true, &[Type("ConfinedEnvOptions")], "./env.ts");
    link(module, true, &[Value("findAliasedPaths")], "./aliases.ts");
    link(
        module,
        true,
        &[Type("AliasScan"), Type("AliasScanOptions")],
        "./aliases.ts",
    );
    link(
        module,
        true,
        &[Value("descendantsOf"), Value("terminateConfined")],
        "./terminate.ts",
    );
    link(
        module,
        true,
        &[
            Value("parseCpuTime"),
            Value("resourceEnforcement"),
            Value("sampleTree"),
            Value("superviseConfined"),
        ],
        "./supervise.ts",
    );
    link(
        module,
        true,
        &[Type("Supervision"), Type("SuperviseOptions"), Type("SupervisionResult")],
        "./supervise.ts",
    );
    link(
        module,
        true,
        &[Type("TerminateOptions"), Type("TerminateResult")],
        "./terminate.ts",
    );
    link(
        module,
        true,
        &[
            Value("defaultTempRoots"),
            Value("hardenedDeniedPaths"),
            Value("nodePathResolver"),
        ],
        "./fs/resolver.ts",
    );
    link(
        module,
        true,
        &[Value("openConfinedWrite"), Value("writeConfinedFile")],
        "./open.ts",
    );
    link(module, true, &[Type("ConfinedOpenOptions")], "./open.ts");
    link(
        module,
        true,
        &[Value("sandboxChildStarted"), Value("sandboxSpawnOptions")],
        "./spawn.ts",
    );
    link(
        module,
        true,
        &[Type("SandboxSpawnInput"), Type("SandboxSpawnOptions")],
        "./spawn.ts",
    );
    link(
        module,
        true,
        &[Value("bwrapNetworkEnforcement"), Value("BWRAP_STATUS_FD")],
        "./backends/bwrap.ts",
    );
    link(
        module,
        true,
        &[
            Value("SEATBELT_RUNNER_FAILURE_RULES"),
            Value("seatbeltNetworkEnforcement"),
            Value("seatbeltProfileAccepted"),
        ],
        "./backends/seatbelt.ts",
    );
    link(
        module,
        true,
        &[
            Value("MINIMUM_SAFE_BWRAP_VERSION"),
            Value("PLATFORM_CHAINS"),
            Value("isSafeBubblewrapVersion"),
            Value("platformChain"),
            Value("probeRunner"),
            Value("runnerDescriptor"),
        ],
        "./select.ts",
    );
    link(
        module,
        true,
        &[Type("RunnerDescriptor"), Type("RunnerId")],
        "./select.ts",
    );
    link(module, true, &[Type("BwrapVariant")], "./backends/bwrap.ts");
    link(
        module,
        true,
        &[Value("WINDOWS_UNAVAILABLE_REASON")],
        "./backends/windows.ts",
    );
}
