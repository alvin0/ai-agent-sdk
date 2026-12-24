use super::{Module, Registry, export_typed_string};

#[path = "../../../rust/core/src/node/auth_http2_defaults.rs"]
mod auth_defaults;
#[path = "../../../rust/core/src/node/auth_paths.rs"]
mod auth_paths;
#[path = "../../../rust/core/src/sandbox/node/facade_defaults.rs"]
mod sandbox_defaults;

mod auth_account;
mod auth_antigravity;
mod auth_bridge;
mod auth_cli;
mod auth_copilot;
mod auth_env;
mod auth_file;
mod auth_flows;
mod auth_http2;
mod auth_http2_fetch;
mod auth_http2_pool;
mod auth_loopback;
mod auth_stores;
mod barrels;
#[path = "node_classes.rs"]
mod classes;
mod code_mode_surface;
mod hook_command;
mod hook_protocol;
mod hook_surface;
mod instruction_lookup;
mod instructions;
mod mcp_client;
mod mcp_server;
#[path = "node_runtime.rs"]
mod runtime;
mod sandbox_backends;
mod sandbox_bridge;
mod sandbox_host;
mod sandbox_policy;
mod sandbox_process;
mod sandbox_spawn;
#[path = "node_shapes.rs"]
pub(super) mod shapes;
mod skill;

pub(super) const OUTPUTS: Registry = &[
    (
        "packages/auth-node/src/antigravity-oauth.ts",
        auth_antigravity::environment,
    ),
    ("packages/auth-node/src/antigravity.ts", auth_antigravity::provider),
    (
        "packages/auth-node/src/codex-store.ts",
        auth_stores::auth_node_codex_store,
    ),
    ("packages/auth-node/src/codex.ts", auth_flows::auth_node_codex),
    (
        "packages/auth-node/src/common/account-path.ts",
        auth_account::auth_node_common_account_path,
    ),
    ("packages/auth-node/src/common/bridge.ts", auth_bridge::emit),
    ("packages/auth-node/src/common/cli.ts", auth_cli::emit),
    ("packages/auth-node/src/common/credential-file.ts", auth_file::emit),
    ("packages/auth-node/src/common/loopback.ts", auth_loopback::emit),
    (
        "packages/auth-node/src/copilot-store.ts",
        auth_stores::auth_node_copilot_store,
    ),
    ("packages/auth-node/src/copilot.ts", auth_copilot::auth_node_copilot),
    ("packages/auth-node/src/env.ts", auth_env::emit),
    ("packages/auth-node/src/http2.ts", barrels::auth_node_http2),
    (
        "packages/auth-node/src/http2/default.ts",
        auth_http2_fetch::auth_node_http2_default,
    ),
    (
        "packages/auth-node/src/http2/fetch.ts",
        auth_http2_fetch::auth_node_http2_fetch,
    ),
    ("packages/auth-node/src/http2/pool.ts", auth_http2_pool::emit),
    (
        "packages/auth-node/src/http2/request.ts",
        auth_http2::auth_node_http2_request,
    ),
    (
        "packages/auth-node/src/http2/response.ts",
        auth_http2::auth_node_http2_response,
    ),
    ("packages/auth-node/src/index.ts", barrels::auth_node_index),
    ("packages/code-mode/src/mcp.ts", code_mode_surface::mcp),
    ("packages/code-mode/src/output.ts", code_mode_surface::output),
    ("packages/code-mode/src/provider.ts", code_mode_surface::provider),
    ("packages/code-mode/src/tool.ts", code_mode_surface::tool),
    ("packages/hooks-node/src/command.ts", hook_command::emit),
    ("packages/hooks-node/src/index.ts", barrels::hooks_node_index),
    ("packages/hooks-node/src/protocol.ts", hook_protocol::emit),
    ("packages/hooks-node/src/http.ts", hook_surface::http),
    ("packages/hooks-node/src/settings.ts", hook_surface::settings),
    ("packages/instructions-node/src/bridge.ts", instructions::host),
    ("packages/instructions-node/src/config.ts", instructions::configuration),
    (
        "packages/instructions-node/src/discovery.ts",
        instruction_lookup::instructions_node_discovery,
    ),
    (
        "packages/instructions-node/src/index.ts",
        barrels::instructions_node_index,
    ),
    ("packages/instructions-node/src/render.ts", instructions::render),
    ("packages/instructions-node/src/rust.ts", instructions::bridge),
    ("packages/instructions-node/src/section.ts", instructions::section),
    ("packages/mcp-node-server/src/internal/bridge.ts", mcp_server::bridge),
    (
        "packages/mcp-node-server/src/server/observed-transport.ts",
        mcp_server::transport,
    ),
    ("packages/mcp-node/src/index.ts", mcp_client::emit),
    (
        "packages/sandbox-node/src/aliases.ts",
        sandbox_host::sandbox_node_aliases,
    ),
    (
        "packages/sandbox-node/src/backends/bwrap.ts",
        sandbox_backends::sandbox_node_backends_bwrap,
    ),
    (
        "packages/sandbox-node/src/backends/seatbelt.ts",
        sandbox_backends::sandbox_node_backends_seatbelt,
    ),
    ("packages/sandbox-node/src/backends/windows.ts", windows),
    ("packages/sandbox-node/src/internal/bridge.ts", sandbox_bridge::emit),
    ("packages/sandbox-node/src/doctor.ts", sandbox_policy::doctor),
    ("packages/sandbox-node/src/env.ts", sandbox_policy::env),
    ("packages/sandbox-node/src/fs/resolver.ts", sandbox_process::resolver),
    ("packages/sandbox-node/src/index.ts", barrels::sandbox_node_index),
    ("packages/sandbox-node/src/local.ts", sandbox_host::sandbox_node_local),
    ("packages/sandbox-node/src/spawn.ts", sandbox_spawn::spawn),
    ("packages/sandbox-node/src/supervise.ts", sandbox_process::supervise),
    ("packages/sandbox-node/src/terminate.ts", sandbox_process::terminate),
    (
        "packages/skill-filesystem/src/index.ts",
        barrels::skill_filesystem_index,
    ),
    ("packages/skill-filesystem/src/provider/bridge.ts", skill::bridge),
    (
        "packages/skill-filesystem/src/provider/filesystem-provider.ts",
        skill::provider,
    ),
    ("packages/skill-filesystem/src/provider/plugin.ts", skill::plugin),
];

fn windows(module: &mut Module) {
    module.module_docs(&["Why `win32` has no process-confinement rung in this package."]);
    export_typed_string(
        module,
        "WINDOWS_UNAVAILABLE_REASON",
        "string",
        sandbox_defaults::WINDOWS_UNAVAILABLE_REASON,
    );
}
