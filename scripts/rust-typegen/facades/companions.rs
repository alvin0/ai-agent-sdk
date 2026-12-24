use super::{Binding, Module, Registry, link};

mod a2a;
mod barrels;
mod code_mode;
mod errors;
mod forward;
mod handles;
mod mcp;
mod mcp_server;
mod numeric_probe;
mod options;
mod projection;
mod runtime;
mod sandbox;
mod testkit;
mod testkit_embedding;
mod testkit_report;
mod testkit_runtime;
mod testkit_types;

pub(super) const OUTPUTS: Registry = &[
    ("packages/a2a/src/index.ts", barrels::a2a_index),
    ("packages/a2a/src/client.ts", a2a::client::emit),
    ("packages/a2a/src/internal/rust-runtime/index.ts", a2a::runtime),
    ("packages/a2a/src/client/content.ts", a2a::client_content),
    ("packages/a2a/src/server/executor.ts", a2a::executor::emit),
    ("packages/a2a/src/server.ts", barrels::a2a_server),
    ("packages/code-mode/src/index.ts", barrels::code_mode_index),
    ("packages/mcp/src/client.ts", barrels::mcp_client),
    ("packages/mcp/src/internal/rust-runtime/index.ts", mcp::runtime),
    ("packages/mcp/src/client/protocol-client-host.ts", mcp::connection::emit),
    (
        "packages/mcp/src/client/operation-host.ts",
        mcp::client_operation_host::emit,
    ),
    ("packages/mcp/src/client/connection.ts", barrels::mcp_client_connection),
    ("packages/mcp/src/index.ts", barrels::mcp_index),
    ("packages/mcp/src/server.ts", barrels::mcp_server),
    ("packages/mcp-server/src/index.ts", barrels::mcp_server_index),
    ("packages/mcp-server/src/common/rust.ts", mcp_server::runtime::emit),
    (
        "packages/mcp-server/src/preferred/server.ts",
        mcp_server::preferred_server::emit,
    ),
    ("packages/sandbox/src/index.ts", barrels::sandbox_index),
    ("packages/testkit/src/index.ts", barrels::testkit_index),
    (
        "packages/testkit/src/provider/embedding/runner.ts",
        testkit_embedding::runner,
    ),
    ("packages/testkit/src/provider/report.ts", testkit_report::emit),
    ("packages/testkit/src/provider/runner.ts", testkit::generation_runner),
    ("packages/testkit/src/internal/rust-runtime.ts", testkit_runtime::emit),
    (
        "packages/testkit/src/provider/embedding/types.ts",
        testkit_types::embedding,
    ),
    (
        "packages/testkit/src/provider/embedding/index.ts",
        barrels::testkit_provider_embedding_index,
    ),
    ("packages/code-mode/src/normalize.ts", code_mode::normalize),
    ("packages/code-mode/src/runtime.ts", code_mode::runtime),
    ("packages/code-mode/src/render-types.ts", code_mode::render_types),
    ("packages/code-mode/src/types.ts", code_mode::types),
    ("packages/sandbox/src/classify.ts", sandbox::classify),
    ("packages/sandbox/src/entries.ts", sandbox::entries),
    ("packages/sandbox/src/exec-types.ts", sandbox::exec_types),
    ("packages/sandbox/src/errors.ts", sandbox::errors::emit),
    ("packages/sandbox/src/exec.ts", sandbox::exec::emit),
    ("packages/sandbox/src/exec-shell.ts", sandbox::exec::shell),
    ("packages/sandbox/src/path.ts", sandbox::path),
    ("packages/sandbox/src/mode.ts", sandbox::modes::mode),
    ("packages/sandbox/src/network.ts", sandbox::modes::network),
    ("packages/sandbox/src/resources.ts", sandbox::resources::emit),
    ("packages/sandbox/src/roots.ts", sandbox::roots::emit),
    ("packages/sandbox/src/violation.ts", sandbox::violation),
    ("packages/sandbox/src/approval.ts", sandbox::surface::approval),
    ("packages/sandbox/src/fence.ts", sandbox::surface::fence),
    ("packages/sandbox/src/policy.ts", sandbox::surface::policy),
    ("packages/a2a/src/client/http-redirect.ts", a2a::client_http_redirect),
    ("packages/mcp/src/client/http-client.ts", mcp::client_http_client),
    (
        "packages/mcp/src/client/connection-startup.ts",
        mcp::client_connection_startup,
    ),
    ("packages/mcp/src/client/http-security.ts", mcp::client_http_security),
    (
        "packages/mcp-server/src/server/advanced-calls.ts",
        mcp_server::server_advanced_calls,
    ),
    (
        "packages/mcp-server/src/server/advanced-support.ts",
        mcp_server::server_advanced_support,
    ),
    (
        "packages/testkit/src/provider/embedding/mapping-batching-checks.ts",
        testkit::mapping_batching,
    ),
    (
        "packages/testkit/src/provider/embedding/lifecycle-retry-checks.ts",
        testkit::lifecycle_retry,
    ),
    (
        "packages/testkit/src/provider/embedding/cache-space-checks.ts",
        testkit::cache_space,
    ),
    (
        "packages/testkit/src/provider/embedding/plugin-observation-checks.ts",
        testkit::plugin_observation,
    ),
    (
        "packages/sandbox/src/internal/rust-runtime/index.ts",
        sandbox::runtime::emit,
    ),
];
