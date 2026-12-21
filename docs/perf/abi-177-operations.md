# ABI 177 tracked JS operations

Counts are for a single checked cold iteration per workload, with an instrumented development carrier. These probes track calls into the Js trait. They do not count JS executing entirely on the host, direct binding entries, or time. Paths are relative to rust/core/src/js_glue unless otherwise indicated. Each column is native / WASM.

## profile-before

### Module

| Location | agent-stream-3x4 | program-4 | team-3 |
|---|---:|---:|---:|
| **Total** | 528 / 601 | 35 / 39 | 627 / 723 |
| `session.rs` | 110 / 120 | 0 / 0 | 119 / 129 |
| `callback.rs` | 38 / 54 | 0 / 0 | 56 / 78 |
| `agent/agent_helpers/session.rs` | 25 / 25 | 0 / 0 | 82 / 82 |
| `session/construction.rs` | 41 / 43 | 0 / 0 | 41 / 43 |
| `iterable.rs` | 36 / 44 | 0 / 0 | 36 / 44 |
| `session/options.rs` | 29 / 33 | 0 / 0 | 29 / 33 |
| `session/setup.rs` | 29 / 29 | 0 / 0 | 29 / 29 |
| `memory_host.rs` | 21 / 24 | 0 / 0 | 21 / 24 |
| `instance_glue.rs` | 19 / 21 | 0 / 0 | 19 / 21 |
| `hook_adapters/lifecycle/session.rs` | 19 / 19 | 0 / 0 | 19 / 19 |
| `session/binding.rs` | 11 / 15 | 0 / 0 | 12 / 17 |
| `memory_capacity.rs` | 13 / 13 | 0 / 0 | 13 / 13 |
| `session_input.rs` | 13 / 13 | 0 / 0 | 13 / 13 |
| `turn_helpers.rs` | 5 / 5 | 0 / 0 | 20 / 20 |
| `sync_policy.rs` | 9 / 15 | 0 / 0 | 9 / 15 |
| `agent/tool_registry.rs` | 7 / 8 | 14 / 17 | 0 / 0 |
| `agent/agent_helpers.rs` | 4 / 6 | 0 / 0 | 13 / 21 |
| `session_memory.rs` | 10 / 12 | 0 / 0 | 10 / 12 |
| `message.rs` | 0 / 0 | 20 / 21 | 0 / 0 |
| `agent/session_support.rs` | 10 / 10 | 0 / 0 | 10 / 10 |
| `context_sections.rs` | 9 / 9 | 0 / 0 | 9 / 9 |
| `agent/session_support/common.rs` | 9 / 12 | 0 / 0 | 6 / 8 |
| `hook_adapters.rs` | 7 / 8 | 0 / 0 | 7 / 8 |
| `agent.rs` | 6 / 8 | 0 / 0 | 6 / 8 |
| `handles.rs` | 6 / 8 | 0 / 0 | 6 / 8 |
| `promise.rs` | 7 / 7 | 0 / 0 | 7 / 7 |
| `agent/program_exposure.rs` | 6 / 6 | 0 / 0 | 6 / 6 |
| `rust/wasm/src/js_glue.rs` | 0 / 5 | 0 / 0 | 0 / 17 |
| `hook_adapters/scope.rs` | 5 / 5 | 0 / 0 | 5 / 5 |
| `session/setup/code_mode.rs` | 5 / 5 | 0 / 0 | 5 / 5 |
| `image_retention_options.rs` | 4 / 4 | 0 / 0 | 4 / 4 |
| `memory_host/config.rs` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session/construction/catalogs.rs` | 3 / 3 | 0 / 0 | 3 / 3 |
| `hook_adapters/lifecycle/end.rs` | 2 / 3 | 0 / 0 | 2 / 3 |
| `session/lifecycle.rs` | 2 / 3 | 0 / 0 | 2 / 3 |
| `agent/tool_errors.rs` | 1 / 1 | 0 / 0 | 1 / 1 |
| `binding.rs` | 2 / 0 | 0 / 0 | 2 / 0 |
| `core_dispatch.rs` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/compactor.rs` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/tool_definition.rs` | 0 / 0 | 1 / 1 | 0 / 0 |

### Call site

| Location | agent-stream-3x4 | program-4 | team-3 |
|---|---:|---:|---:|
| **Total** | 528 / 601 | 35 / 39 | 627 / 723 |
| `session.rs:207 get` | 21 / 21 | 0 / 0 | 24 / 24 |
| `session.rs:27 get` | 14 / 14 | 0 / 0 | 16 / 16 |
| `session/construction.rs:203 get` | 12 / 12 | 0 / 0 | 12 / 12 |
| `session/options.rs:101 get` | 12 / 12 | 0 / 0 | 12 / 12 |
| `session.rs:216 call` | 11 / 11 | 0 / 0 | 11 / 11 |
| `session.rs:216 get` | 11 / 11 | 0 / 0 | 11 / 11 |
| `agent/agent_helpers/session.rs:126 set` | 4 / 4 | 0 / 0 | 16 / 16 |
| `callback.rs:26 function` | 9 / 9 | 0 / 0 | 9 / 9 |
| `callback.rs:27 call` | 9 / 9 | 0 / 0 | 9 / 9 |
| `callback.rs:42 call` | 6 / 6 | 0 / 0 | 12 / 12 |
| `session_input.rs:36 set` | 9 / 9 | 0 / 0 | 9 / 9 |
| `iterable.rs:20 get` | 8 / 8 | 0 / 0 | 8 / 8 |
| `agent/agent_helpers/session.rs:141 get` | 3 / 3 | 0 / 0 | 12 / 12 |
| `agent/agent_helpers/session.rs:142 get` | 3 / 3 | 0 / 0 | 12 / 12 |
| `agent/agent_helpers/session.rs:143 get` | 3 / 3 | 0 / 0 | 12 / 12 |
| `agent/agent_helpers/session.rs:8 get` | 4 / 4 | 0 / 0 | 10 / 10 |
| `session.rs:152 get` | 7 / 7 | 0 / 0 | 7 / 7 |
| `session.rs:155 call` | 7 / 7 | 0 / 0 | 7 / 7 |
| `session.rs:232 set` | 7 / 7 | 0 / 0 | 7 / 7 |
| `hook_adapters/lifecycle/session.rs:24 set` | 6 / 6 | 0 / 0 | 6 / 6 |
| `session.rs:211 set` | 6 / 6 | 0 / 0 | 6 / 6 |
| `session/construction.rs:14 set` | 6 / 6 | 0 / 0 | 6 / 6 |
| `agent/agent_helpers.rs:31 call` | 2 / 2 | 0 / 0 | 8 / 8 |
| `memory_capacity.rs:16 function` | 5 / 5 | 0 / 0 | 5 / 5 |
| `memory_capacity.rs:17 set` | 5 / 5 | 0 / 0 | 5 / 5 |
| `memory_host.rs:53 set` | 5 / 5 | 0 / 0 | 5 / 5 |
| `session.rs:220 get` | 5 / 5 | 0 / 0 | 5 / 5 |
| `session.rs:220 new_instance` | 5 / 5 | 0 / 0 | 5 / 5 |
| `turn_helpers.rs:148 get` | 2 / 2 | 0 / 0 | 8 / 8 |
| `callback.rs:27 get` | 0 / 9 | 0 / 0 | 0 / 9 |
| `callback.rs:38 function` | 3 / 3 | 0 / 0 | 6 / 6 |
| `callback.rs:42 get` | 0 / 6 | 0 / 0 | 0 / 12 |
| `callback.rs:45 get` | 3 / 3 | 0 / 0 | 6 / 6 |
| `callback.rs:45 new_instance` | 3 / 3 | 0 / 0 | 6 / 6 |
| `callback.rs:45 set` | 3 / 3 | 0 / 0 | 6 / 6 |
| `session.rs:148 get` | 3 / 6 | 0 / 0 | 3 / 6 |
| `instance_glue.rs:46 set` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:19 call` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:21 call` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:22 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:26 call` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:28 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:30 call` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:32 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session/options.rs:85 call` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session/setup.rs:13 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session/setup.rs:14 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session/setup.rs:15 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session/setup.rs:16 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session/setup.rs:17 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `sync_policy.rs:107 call` | 4 / 4 | 0 / 0 | 4 / 4 |
| `agent/agent_helpers.rs:16 get` | 2 / 2 | 0 / 0 | 5 / 5 |
| `session.rs:155 get` | 0 / 7 | 0 / 0 | 0 / 7 |
| `session.rs:236 get` | 3 / 3 | 0 / 0 | 4 / 4 |
| `session/binding.rs:21 call` | 3 / 3 | 0 / 0 | 4 / 4 |
| `hook_adapters.rs:147 set` | 3 / 3 | 0 / 0 | 3 / 3 |
| `hook_adapters/lifecycle/session.rs:63 get` | 3 / 3 | 0 / 0 | 3 / 3 |
| `hook_adapters/scope.rs:47 set` | 3 / 3 | 0 / 0 | 3 / 3 |
| `memory_capacity.rs:7 get` | 3 / 3 | 0 / 0 | 3 / 3 |
| `memory_host.rs:36 get` | 3 / 3 | 0 / 0 | 3 / 3 |
| `memory_host/config.rs:9 get` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session.rs:148 call` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session.rs:262 get` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session.rs:302 set` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session/construction.rs:328 set` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session/options.rs:85 get` | 1 / 5 | 0 / 0 | 1 / 5 |
| `sync_policy.rs:107 get` | 1 / 5 | 0 / 0 | 1 / 5 |
| `agent/agent_helpers.rs:31 get` | 0 / 2 | 0 / 0 | 0 / 8 |
| `agent/agent_helpers/session.rs:128 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `agent/agent_helpers/session.rs:129 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `agent/agent_helpers/session.rs:130 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `agent/agent_helpers/session.rs:155 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `rust/wasm/src/js_glue.rs:80 call` | 0 / 2 | 0 / 0 | 0 / 8 |
| `rust/wasm/src/js_glue.rs:80 get` | 0 / 2 | 0 / 0 | 0 / 8 |
| `session.rs:35 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `turn_helpers.rs:11 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `turn_helpers.rs:12 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `turn_helpers.rs:14 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `agent.rs:202 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `agent/session_support.rs:12 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `agent/session_support.rs:14 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `agent/session_support.rs:15 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `agent/session_support.rs:16 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `agent/session_support.rs:17 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `agent/session_support/common.rs:14 set` | 2 / 2 | 0 / 0 | 2 / 2 |
| `context_sections.rs:12 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `context_sections.rs:13 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `context_sections.rs:14 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `handles.rs:14 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `handles.rs:14 new_instance` | 2 / 2 | 0 / 0 | 2 / 2 |
| `hook_adapters/lifecycle/session.rs:16 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `hook_adapters/lifecycle/session.rs:41 set` | 2 / 2 | 0 / 0 | 2 / 2 |
| `image_retention_options.rs:12 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `instance_glue.rs:11 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `instance_glue.rs:12 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `instance_glue.rs:13 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `instance_glue.rs:14 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `instance_glue.rs:51 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `iterable.rs:19 get` | 0 / 4 | 0 / 0 | 0 / 4 |
| `iterable.rs:21 get` | 0 / 4 | 0 / 0 | 0 / 4 |
| `memory_host.rs:18 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `memory_host.rs:19 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `memory_host.rs:20 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `message.rs:21 set` | 0 / 0 | 4 / 4 | 0 / 0 |
| `session/binding.rs:13 set` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/binding.rs:17 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/construction.rs:178 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/construction.rs:20 set` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/construction.rs:237 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/construction.rs:246 set` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/options.rs:109 call` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/options.rs:109 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/options.rs:12 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/options.rs:13 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/setup.rs:40 call` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/setup.rs:40 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/setup/code_mode.rs:27 set` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session_input.rs:13 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session_input.rs:13 set` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/binding.rs:21 get` | 0 / 3 | 0 / 0 | 0 / 4 |
| `agent.rs:204 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `agent/session_support/common.rs:17 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `agent/tool_registry.rs:32 get` | 1 / 1 | 2 / 2 | 0 / 0 |
| `agent/tool_registry.rs:6 get` | 1 / 1 | 2 / 2 | 0 / 0 |
| `agent/tool_registry.rs:7 get` | 1 / 1 | 2 / 2 | 0 / 0 |
| `agent/tool_registry.rs:8 get` | 1 / 1 | 2 / 2 | 0 / 0 |
| `hook_adapters/lifecycle/end.rs:16 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `memory_host.rs:248 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `session/construction.rs:21 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `sync_policy.rs:116 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `sync_policy.rs:80 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `agent.rs:203 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent.rs:204 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent.rs:205 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/agent_helpers/session.rs:12 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/agent_helpers/session.rs:12 new_instance` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/agent_helpers/session.rs:12 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/agent_helpers/session.rs:13 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/program_exposure.rs:11 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/program_exposure.rs:13 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/program_exposure.rs:14 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/program_exposure.rs:5 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/program_exposure.rs:6 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/program_exposure.rs:7 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/session_support/common.rs:17 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/session_support/common.rs:22 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/session_support/common.rs:24 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/tool_errors.rs:5 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/tool_registry.rs:11 get` | 1 / 1 | 1 / 1 | 0 / 0 |
| `agent/tool_registry.rs:11 new_instance` | 1 / 1 | 1 / 1 | 0 / 0 |
| `agent/tool_registry.rs:43 call` | 1 / 1 | 1 / 1 | 0 / 0 |
| `callback.rs:82 function` | 1 / 1 | 0 / 0 | 1 / 1 |
| `callback.rs:90 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `context_sections.rs:59 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `context_sections.rs:73 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `context_sections.rs:73 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `core_dispatch.rs:156 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `handles.rs:34 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `handles.rs:38 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters.rs:158 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters.rs:159 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters.rs:161 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters.rs:59 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/end.rs:16 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/session.rs:13 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/session.rs:15 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/session.rs:15 new_instance` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/session.rs:30 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/session.rs:30 new_instance` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/session.rs:68 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/scope.rs:50 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/scope.rs:50 new_instance` | 1 / 1 | 0 / 0 | 1 / 1 |
| `image_retention_options.rs:10 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `image_retention_options.rs:11 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `instance_glue.rs:27 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `instance_glue.rs:28 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `instance_glue.rs:49 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `instance_glue.rs:50 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `instance_glue.rs:51 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `memory_host.rs:248 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `memory_host.rs:38 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `memory_host.rs:39 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `memory_host.rs:54 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `memory_host.rs:54 new_instance` | 1 / 1 | 0 / 0 | 1 / 1 |
| `memory_host.rs:57 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `message.rs:19 set` | 0 / 0 | 2 / 2 | 0 / 0 |
| `message.rs:6 get` | 0 / 0 | 2 / 2 | 0 / 0 |
| `message.rs:7 get` | 0 / 0 | 2 / 2 | 0 / 0 |
| `promise.rs:18 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `promise.rs:182 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `promise.rs:19 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `promise.rs:21 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `promise.rs:23 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `promise.rs:24 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `promise.rs:25 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/binding.rs:12 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/binding.rs:14 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/binding.rs:15 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/binding.rs:18 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/compactor.rs:13 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:124 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:131 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:142 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:147 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:183 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:21 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:213 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:22 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:23 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:234 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:60 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction/catalogs.rs:14 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction/catalogs.rs:19 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction/catalogs.rs:60 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/lifecycle.rs:120 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/lifecycle.rs:121 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/options.rs:15 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/options.rs:16 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/options.rs:28 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/options.rs:78 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup.rs:22 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup.rs:23 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup.rs:45 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup.rs:75 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup.rs:76 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup/code_mode.rs:51 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup/code_mode.rs:77 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup/code_mode.rs:79 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:11 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:12 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:13 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:14 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:15 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:214 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:214 new_instance` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:218 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:219 function` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:220 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `sync_policy.rs:116 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `sync_policy.rs:80 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/tool_registry.rs:53 get` | 0 / 0 | 1 / 2 | 0 / 0 |
| `agent.rs:203 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `agent/session_support/common.rs:24 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `agent/session_support/common.rs:74 get` | 1 / 1 | 0 / 0 | 0 / 0 |
| `agent/session_support/common.rs:74 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 |
| `agent/session_support/common.rs:85 call` | 1 / 1 | 0 / 0 | 0 / 0 |
| `agent/tool_definition.rs:45 get` | 0 / 0 | 1 / 1 | 0 / 0 |
| `agent/tool_registry.rs:43 get` | 0 / 1 | 0 / 1 | 0 / 0 |
| `agent/tool_registry.rs:49 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `agent/tool_registry.rs:53 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `binding.rs:20 call` | 1 / 0 | 0 / 0 | 1 / 0 |
| `binding.rs:20 get` | 1 / 0 | 0 / 0 | 1 / 0 |
| `callback.rs:90 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `handles.rs:34 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `handles.rs:38 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `hook_adapters.rs:59 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `instance_glue.rs:27 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `instance_glue.rs:49 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `memory_host.rs:38 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `memory_host.rs:57 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `message.rs:10 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:10 get` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:11 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:11 get` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:17 get` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:18 get` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:20 set` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:25 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:27 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:9 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `rust/wasm/src/js_glue.rs:303 call` | 0 / 1 | 0 / 0 | 0 / 1 |
| `session/binding.rs:18 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `session/construction.rs:183 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `session/lifecycle.rs:121 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `session_memory.rs:218 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `session_memory.rs:220 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `agent/session_support/common.rs:85 get` | 0 / 1 | 0 / 0 | 0 / 0 |
| `agent/tool_registry.rs:49 get` | 0 / 0 | 0 / 1 | 0 / 0 |
| `message.rs:9 get` | 0 / 0 | 0 / 1 | 0 / 0 |

## profile-final

### Module

| Location | agent-stream-3x4 | program-4 | team-3 |
|---|---:|---:|---:|
| **Total** | 473 / 533 | 35 / 39 | 572 / 655 |
| `session.rs` | 96 / 102 | 0 / 0 | 105 / 111 |
| `agent/agent_helpers/session.rs` | 19 / 19 | 0 / 0 | 76 / 76 |
| `iterable.rs` | 36 / 44 | 0 / 0 | 36 / 44 |
| `session/construction.rs` | 38 / 40 | 0 / 0 | 38 / 40 |
| `callback.rs` | 20 / 27 | 0 / 0 | 38 / 51 |
| `session/options.rs` | 29 / 33 | 0 / 0 | 29 / 33 |
| `session/setup.rs` | 29 / 29 | 0 / 0 | 29 / 29 |
| `memory_host.rs` | 21 / 24 | 0 / 0 | 21 / 24 |
| `instance_glue.rs` | 19 / 21 | 0 / 0 | 19 / 21 |
| `hook_adapters/lifecycle/session.rs` | 19 / 19 | 0 / 0 | 19 / 19 |
| `session/binding.rs` | 11 / 15 | 0 / 0 | 12 / 17 |
| `memory_capacity.rs` | 13 / 13 | 0 / 0 | 13 / 13 |
| `turn_helpers.rs` | 5 / 5 | 0 / 0 | 20 / 20 |
| `sync_policy.rs` | 9 / 15 | 0 / 0 | 9 / 15 |
| `agent/tool_registry.rs` | 7 / 8 | 14 / 17 | 0 / 0 |
| `session_memory.rs` | 10 / 12 | 0 / 0 | 10 / 12 |
| `message.rs` | 0 / 0 | 20 / 21 | 0 / 0 |
| `agent/agent_helpers.rs` | 3 / 5 | 0 / 0 | 12 / 20 |
| `agent/session_support.rs` | 10 / 10 | 0 / 0 | 10 / 10 |
| `context_sections.rs` | 9 / 9 | 0 / 0 | 9 / 9 |
| `agent/session_support/common.rs` | 9 / 12 | 0 / 0 | 6 / 8 |
| `hook_adapters.rs` | 7 / 8 | 0 / 0 | 7 / 8 |
| `agent.rs` | 6 / 8 | 0 / 0 | 6 / 8 |
| `handles.rs` | 6 / 8 | 0 / 0 | 6 / 8 |
| `promise.rs` | 7 / 7 | 0 / 0 | 7 / 7 |
| `agent/program_exposure.rs` | 6 / 6 | 0 / 0 | 6 / 6 |
| `rust/wasm/src/js_glue.rs` | 0 / 5 | 0 / 0 | 0 / 17 |
| `hook_adapters/scope.rs` | 5 / 5 | 0 / 0 | 5 / 5 |
| `session/setup/code_mode.rs` | 5 / 5 | 0 / 0 | 5 / 5 |
| `image_retention_options.rs` | 4 / 4 | 0 / 0 | 4 / 4 |
| `memory_host/config.rs` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session/construction/catalogs.rs` | 3 / 3 | 0 / 0 | 3 / 3 |
| `hook_adapters/lifecycle/end.rs` | 2 / 3 | 0 / 0 | 2 / 3 |
| `session/lifecycle.rs` | 2 / 3 | 0 / 0 | 2 / 3 |
| `agent/tool_errors.rs` | 1 / 1 | 0 / 0 | 1 / 1 |
| `binding.rs` | 2 / 0 | 0 / 0 | 2 / 0 |
| `core_dispatch.rs` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/compactor.rs` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/tool_definition.rs` | 0 / 0 | 1 / 1 | 0 / 0 |

### Call site

| Location | agent-stream-3x4 | program-4 | team-3 |
|---|---:|---:|---:|
| **Total** | 473 / 533 | 35 / 39 | 572 / 655 |
| `session.rs:200 get` | 21 / 21 | 0 / 0 | 24 / 24 |
| `session.rs:27 get` | 14 / 14 | 0 / 0 | 16 / 16 |
| `session/construction.rs:198 get` | 12 / 12 | 0 / 0 | 12 / 12 |
| `session/options.rs:101 get` | 12 / 12 | 0 / 0 | 12 / 12 |
| `session.rs:209 call` | 11 / 11 | 0 / 0 | 11 / 11 |
| `session.rs:209 get` | 11 / 11 | 0 / 0 | 11 / 11 |
| `agent/agent_helpers/session.rs:126 set` | 4 / 4 | 0 / 0 | 16 / 16 |
| `callback.rs:42 call` | 6 / 6 | 0 / 0 | 12 / 12 |
| `iterable.rs:20 get` | 8 / 8 | 0 / 0 | 8 / 8 |
| `agent/agent_helpers/session.rs:141 get` | 3 / 3 | 0 / 0 | 12 / 12 |
| `agent/agent_helpers/session.rs:142 get` | 3 / 3 | 0 / 0 | 12 / 12 |
| `agent/agent_helpers/session.rs:143 get` | 3 / 3 | 0 / 0 | 12 / 12 |
| `session.rs:225 set` | 7 / 7 | 0 / 0 | 7 / 7 |
| `hook_adapters/lifecycle/session.rs:24 set` | 6 / 6 | 0 / 0 | 6 / 6 |
| `session/construction.rs:14 set` | 6 / 6 | 0 / 0 | 6 / 6 |
| `agent/agent_helpers.rs:31 call` | 2 / 2 | 0 / 0 | 8 / 8 |
| `agent/agent_helpers/session.rs:8 get` | 2 / 2 | 0 / 0 | 8 / 8 |
| `memory_capacity.rs:16 function` | 5 / 5 | 0 / 0 | 5 / 5 |
| `memory_capacity.rs:17 set` | 5 / 5 | 0 / 0 | 5 / 5 |
| `memory_host.rs:53 set` | 5 / 5 | 0 / 0 | 5 / 5 |
| `turn_helpers.rs:148 get` | 2 / 2 | 0 / 0 | 8 / 8 |
| `callback.rs:38 function` | 3 / 3 | 0 / 0 | 6 / 6 |
| `callback.rs:42 get` | 0 / 6 | 0 / 0 | 0 / 12 |
| `callback.rs:45 get` | 3 / 3 | 0 / 0 | 6 / 6 |
| `callback.rs:45 new_instance` | 3 / 3 | 0 / 0 | 6 / 6 |
| `callback.rs:45 set` | 3 / 3 | 0 / 0 | 6 / 6 |
| `session.rs:141 get` | 3 / 6 | 0 / 0 | 3 / 6 |
| `instance_glue.rs:46 set` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:19 call` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:21 call` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:22 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:26 call` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:28 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:30 call` | 4 / 4 | 0 / 0 | 4 / 4 |
| `iterable.rs:32 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session.rs:204 set` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session/options.rs:85 call` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session/setup.rs:13 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session/setup.rs:14 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session/setup.rs:15 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session/setup.rs:16 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session/setup.rs:17 get` | 4 / 4 | 0 / 0 | 4 / 4 |
| `sync_policy.rs:107 call` | 4 / 4 | 0 / 0 | 4 / 4 |
| `session.rs:229 get` | 3 / 3 | 0 / 0 | 4 / 4 |
| `session/binding.rs:21 call` | 3 / 3 | 0 / 0 | 4 / 4 |
| `hook_adapters.rs:147 set` | 3 / 3 | 0 / 0 | 3 / 3 |
| `hook_adapters/lifecycle/session.rs:63 get` | 3 / 3 | 0 / 0 | 3 / 3 |
| `hook_adapters/scope.rs:47 set` | 3 / 3 | 0 / 0 | 3 / 3 |
| `memory_capacity.rs:7 get` | 3 / 3 | 0 / 0 | 3 / 3 |
| `memory_host.rs:36 get` | 3 / 3 | 0 / 0 | 3 / 3 |
| `memory_host/config.rs:9 get` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session.rs:141 call` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session.rs:145 get` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session.rs:148 call` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session.rs:213 get` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session.rs:213 new_instance` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session.rs:255 get` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session.rs:295 set` | 3 / 3 | 0 / 0 | 3 / 3 |
| `session/options.rs:85 get` | 1 / 5 | 0 / 0 | 1 / 5 |
| `sync_policy.rs:107 get` | 1 / 5 | 0 / 0 | 1 / 5 |
| `agent/agent_helpers.rs:16 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `agent/agent_helpers.rs:31 get` | 0 / 2 | 0 / 0 | 0 / 8 |
| `agent/agent_helpers/session.rs:128 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `agent/agent_helpers/session.rs:129 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `agent/agent_helpers/session.rs:130 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `agent/agent_helpers/session.rs:155 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `rust/wasm/src/js_glue.rs:80 call` | 0 / 2 | 0 / 0 | 0 / 8 |
| `rust/wasm/src/js_glue.rs:80 get` | 0 / 2 | 0 / 0 | 0 / 8 |
| `session.rs:35 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `turn_helpers.rs:11 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `turn_helpers.rs:12 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `turn_helpers.rs:14 get` | 1 / 1 | 0 / 0 | 4 / 4 |
| `agent.rs:202 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `agent/session_support.rs:12 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `agent/session_support.rs:14 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `agent/session_support.rs:15 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `agent/session_support.rs:16 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `agent/session_support.rs:17 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `agent/session_support/common.rs:14 set` | 2 / 2 | 0 / 0 | 2 / 2 |
| `context_sections.rs:12 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `context_sections.rs:13 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `context_sections.rs:14 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `handles.rs:14 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `handles.rs:14 new_instance` | 2 / 2 | 0 / 0 | 2 / 2 |
| `hook_adapters/lifecycle/session.rs:16 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `hook_adapters/lifecycle/session.rs:41 set` | 2 / 2 | 0 / 0 | 2 / 2 |
| `image_retention_options.rs:12 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `instance_glue.rs:11 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `instance_glue.rs:12 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `instance_glue.rs:13 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `instance_glue.rs:14 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `instance_glue.rs:51 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `iterable.rs:19 get` | 0 / 4 | 0 / 0 | 0 / 4 |
| `iterable.rs:21 get` | 0 / 4 | 0 / 0 | 0 / 4 |
| `memory_host.rs:18 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `memory_host.rs:19 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `memory_host.rs:20 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `message.rs:21 set` | 0 / 0 | 4 / 4 | 0 / 0 |
| `session/binding.rs:13 set` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/binding.rs:17 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/construction.rs:173 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/construction.rs:20 set` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/construction.rs:232 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/construction.rs:241 set` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/options.rs:109 call` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/options.rs:109 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/options.rs:12 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/options.rs:13 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/setup.rs:40 call` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/setup.rs:40 get` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/setup/code_mode.rs:27 set` | 2 / 2 | 0 / 0 | 2 / 2 |
| `session/binding.rs:21 get` | 0 / 3 | 0 / 0 | 0 / 4 |
| `agent.rs:204 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `agent/session_support/common.rs:17 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `agent/tool_registry.rs:32 get` | 1 / 1 | 2 / 2 | 0 / 0 |
| `agent/tool_registry.rs:6 get` | 1 / 1 | 2 / 2 | 0 / 0 |
| `agent/tool_registry.rs:7 get` | 1 / 1 | 2 / 2 | 0 / 0 |
| `agent/tool_registry.rs:8 get` | 1 / 1 | 2 / 2 | 0 / 0 |
| `hook_adapters/lifecycle/end.rs:16 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `memory_host.rs:248 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `session.rs:148 get` | 0 / 3 | 0 / 0 | 0 / 3 |
| `session/construction.rs:21 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `sync_policy.rs:116 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `sync_policy.rs:80 get` | 1 / 2 | 0 / 0 | 1 / 2 |
| `agent.rs:203 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent.rs:204 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent.rs:205 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/program_exposure.rs:11 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/program_exposure.rs:13 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/program_exposure.rs:14 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/program_exposure.rs:5 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/program_exposure.rs:6 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/program_exposure.rs:7 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/session_support/common.rs:17 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/session_support/common.rs:22 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/session_support/common.rs:24 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/tool_errors.rs:5 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/tool_registry.rs:11 get` | 1 / 1 | 1 / 1 | 0 / 0 |
| `agent/tool_registry.rs:11 new_instance` | 1 / 1 | 1 / 1 | 0 / 0 |
| `agent/tool_registry.rs:43 call` | 1 / 1 | 1 / 1 | 0 / 0 |
| `callback.rs:82 function` | 1 / 1 | 0 / 0 | 1 / 1 |
| `callback.rs:90 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `context_sections.rs:59 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `context_sections.rs:73 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `context_sections.rs:73 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `core_dispatch.rs:156 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `handles.rs:34 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `handles.rs:38 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters.rs:158 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters.rs:159 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters.rs:161 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters.rs:59 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/end.rs:16 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/session.rs:13 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/session.rs:15 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/session.rs:15 new_instance` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/session.rs:30 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/session.rs:30 new_instance` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/lifecycle/session.rs:68 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/scope.rs:50 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `hook_adapters/scope.rs:50 new_instance` | 1 / 1 | 0 / 0 | 1 / 1 |
| `image_retention_options.rs:10 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `image_retention_options.rs:11 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `instance_glue.rs:27 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `instance_glue.rs:28 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `instance_glue.rs:49 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `instance_glue.rs:50 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `instance_glue.rs:51 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `memory_host.rs:248 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `memory_host.rs:38 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `memory_host.rs:39 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `memory_host.rs:54 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `memory_host.rs:54 new_instance` | 1 / 1 | 0 / 0 | 1 / 1 |
| `memory_host.rs:57 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `message.rs:19 set` | 0 / 0 | 2 / 2 | 0 / 0 |
| `message.rs:6 get` | 0 / 0 | 2 / 2 | 0 / 0 |
| `message.rs:7 get` | 0 / 0 | 2 / 2 | 0 / 0 |
| `promise.rs:18 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `promise.rs:182 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `promise.rs:19 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `promise.rs:21 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `promise.rs:23 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `promise.rs:24 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `promise.rs:25 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/binding.rs:12 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/binding.rs:14 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/binding.rs:15 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/binding.rs:18 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/compactor.rs:13 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:119 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:126 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:137 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:142 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:178 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:208 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:21 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:22 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:229 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:23 set` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction.rs:55 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction/catalogs.rs:14 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction/catalogs.rs:19 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/construction/catalogs.rs:60 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/lifecycle.rs:120 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/lifecycle.rs:121 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/options.rs:15 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/options.rs:16 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/options.rs:28 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/options.rs:78 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup.rs:22 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup.rs:23 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup.rs:45 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup.rs:75 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup.rs:76 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup/code_mode.rs:51 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup/code_mode.rs:77 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session/setup/code_mode.rs:79 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:11 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:12 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:13 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:14 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:15 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:214 get` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:214 new_instance` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:218 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:219 function` | 1 / 1 | 0 / 0 | 1 / 1 |
| `session_memory.rs:220 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `sync_policy.rs:116 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `sync_policy.rs:80 call` | 1 / 1 | 0 / 0 | 1 / 1 |
| `agent/tool_registry.rs:53 get` | 0 / 0 | 1 / 2 | 0 / 0 |
| `agent.rs:203 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `agent/session_support/common.rs:24 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `agent/session_support/common.rs:74 get` | 1 / 1 | 0 / 0 | 0 / 0 |
| `agent/session_support/common.rs:74 new_instance` | 1 / 1 | 0 / 0 | 0 / 0 |
| `agent/session_support/common.rs:85 call` | 1 / 1 | 0 / 0 | 0 / 0 |
| `agent/tool_definition.rs:45 get` | 0 / 0 | 1 / 1 | 0 / 0 |
| `agent/tool_registry.rs:43 get` | 0 / 1 | 0 / 1 | 0 / 0 |
| `agent/tool_registry.rs:49 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `agent/tool_registry.rs:53 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `binding.rs:20 call` | 1 / 0 | 0 / 0 | 1 / 0 |
| `binding.rs:20 get` | 1 / 0 | 0 / 0 | 1 / 0 |
| `callback.rs:90 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `handles.rs:34 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `handles.rs:38 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `hook_adapters.rs:59 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `instance_glue.rs:27 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `instance_glue.rs:49 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `memory_host.rs:38 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `memory_host.rs:57 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `message.rs:10 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:10 get` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:11 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:11 get` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:17 get` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:18 get` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:20 set` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:25 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:27 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `message.rs:9 call` | 0 / 0 | 1 / 1 | 0 / 0 |
| `rust/wasm/src/js_glue.rs:303 call` | 0 / 1 | 0 / 0 | 0 / 1 |
| `session/binding.rs:18 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `session/construction.rs:178 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `session/lifecycle.rs:121 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `session_memory.rs:218 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `session_memory.rs:220 get` | 0 / 1 | 0 / 0 | 0 / 1 |
| `agent/session_support/common.rs:85 get` | 0 / 1 | 0 / 0 | 0 / 0 |
| `agent/tool_registry.rs:49 get` | 0 / 0 | 0 / 1 | 0 / 0 |
| `message.rs:9 get` | 0 / 0 | 0 / 1 | 0 / 0 |
