#[path = "providers_http_barrels.rs"]
mod http_barrels;
#[path = "providers_oauth_barrels.rs"]
mod oauth_barrels;
#[path = "providers_protocol_barrels.rs"]
mod protocol_barrels;
// Each declaration uses the same type model as the public schema projection.
macro_rules! declaration {
    ($module:expr, $kind:ident { $($fields:tt)* }) => {{
        struct Schema;
        impl Declaration for Schema {
            fn declaration() -> Item {
                Item::$kind { $($fields)* }
            }
        }
        $module.item::<Schema>();
    }};
}

#[path = "providers_a2a.rs"]
mod a2a;
#[path = "providers_agent_binding.rs"]
mod agent_binding;
#[path = "providers_agent_helpers.rs"]
mod agent_helpers;
#[path = "providers_antigravity.rs"]
mod antigravity;
#[path = "providers_antigravity_shape.rs"]
mod antigravity_shape;
#[path = "providers_antigravity_surface.rs"]
mod antigravity_surface;
#[path = "providers_barrels.rs"]
mod barrels;
#[path = "c1c_facades.rs"]
pub(super) mod c1c_facades;
#[path = "c1s_streams.rs"]
mod c1s_streams;
#[path = "providers_call_shape.rs"]
mod call_shape;
#[path = "providers_checked_bridge.rs"]
mod checked_bridge;
#[path = "providers_codex_calls.rs"]
mod codex_calls;
#[path = "providers_codex_effects.rs"]
mod codex_effects;
#[path = "providers_codex_more.rs"]
mod codex_more;
#[path = "providers_codex_oauth.rs"]
mod codex_oauth;
#[path = "providers_codex_surface.rs"]
mod codex_surface;
#[path = "providers_composition_helpers.rs"]
mod composition_helpers;
#[path = "providers_config_constants.rs"]
mod config_constants;
#[path = "providers_context_section.rs"]
mod context_section;
#[path = "providers_copilot_calls.rs"]
mod copilot_calls;
#[path = "providers_copilot_flows.rs"]
mod copilot_flows;
#[path = "providers_copilot_oauth.rs"]
mod copilot_oauth;
#[path = "providers_copilot_support.rs"]
mod copilot_support;
#[path = "providers_copilot_types.rs"]
mod copilot_types;
#[path = "providers_core_glue.rs"]
mod core_glue_facades;
#[path = "providers_core_glue_more.rs"]
mod core_glue_more;
#[path = "providers_core_session.rs"]
mod core_session_surface;
#[path = "providers_core_surface.rs"]
mod core_surface_facades;
#[path = "providers_decision_adapter.rs"]
mod decision_adapter;
#[path = "providers_decision_calls.rs"]
mod decision_calls;
#[path = "providers_decision_handles.rs"]
mod decision_handles;
#[path = "providers_decision_surface.rs"]
mod decision_surface;
#[path = "providers_embedding.rs"]
mod embedding;
#[path = "providers_entry_barrels.rs"]
mod entry_barrels;
#[path = "providers_family.rs"]
mod family;
#[path = "providers_family_shape.rs"]
mod family_shape;
#[path = "providers_forwarders.rs"]
mod forwarders;
#[path = "providers_glue_shape.rs"]
mod glue_shape;
#[path = "providers_host_helpers.rs"]
mod host_helpers;
#[path = "providers_http_auth.rs"]
mod http_auth;
#[path = "providers_http_bridge.rs"]
mod http_bridge;
#[path = "providers_http_connection.rs"]
mod http_connection;
#[path = "providers_http_host.rs"]
mod http_host;
#[path = "providers_http_host_shape.rs"]
mod http_host_shape;
#[path = "providers_http_more.rs"]
mod http_more;
#[path = "providers_http_surface.rs"]
mod http_surface;
#[path = "providers_image_retention.rs"]
mod image_retention;
#[path = "providers_instances.rs"]
mod instances;
#[path = "providers_mcp.rs"]
mod mcp_client;
#[path = "providers_mcp_node.rs"]
mod mcp_node_surface;
#[path = "providers_mcp_server.rs"]
mod mcp_server_surface;
#[path = "providers_observability_node.rs"]
mod observability_node_surface;
#[path = "providers_plugin_shape.rs"]
mod plugin_shape;
#[path = "providers_protocol_anthropic_messages.rs"]
mod protocol_anthropic_messages;
#[path = "providers_protocol_openai_chat_completions.rs"]
mod protocol_openai_chat_completions;
#[path = "providers_protocol_responses.rs"]
mod protocol_responses;
#[path = "providers_protocol_shape.rs"]
mod protocol_shape;
#[path = "providers_protocols.rs"]
mod protocols;
#[path = "providers_provider_codex.rs"]
mod provider_codex;
#[path = "providers_provider_copilot.rs"]
mod provider_copilot;
#[path = "providers_provider_http.rs"]
mod provider_http;
#[path = "providers_provider_typesafe.rs"]
mod provider_typesafe;
#[path = "providers_session_helpers.rs"]
mod session_helpers;
#[path = "providers_state_shape.rs"]
mod state_shape;
#[path = "providers_store_adapters.rs"]
pub(super) mod store_adapters;
#[path = "providers_stream_shape.rs"]
mod stream_shape;
#[path = "providers_team_control_plane.rs"]
mod team_control_plane;
#[path = "providers_team_helpers.rs"]
mod team_helpers;
#[path = "providers_testkit_copilot.rs"]
mod testkit_copilot;
#[path = "providers_testkit_embedding.rs"]
mod testkit_embedding;
#[path = "providers_wire.rs"]
mod wire;
#[path = "providers_wire_error_shape.rs"]
mod wire_error_shape;
#[path = "providers_wire_errors.rs"]
mod wire_errors;
#[path = "providers_wire_shape.rs"]
mod wire_shape;
use super::Registry;

pub(super) const OUTPUTS: Registry = &[
    ("packages/a2a/src/common/deadline.ts", c1s_streams::deadline),
    (
        "packages/decision-adapter/src/transport.ts",
        barrels::decision_adapter_transport,
    ),
    (
        "packages/protocol-anthropic-messages/src/index.ts",
        protocol_barrels::protocol_anthropic_messages_index,
    ),
    (
        "packages/protocol-gemini-interactions/src/index.ts",
        protocol_barrels::protocol_gemini_interactions_index,
    ),
    (
        "packages/protocol-openai-chat-completions/src/index.ts",
        protocol_barrels::protocol_openai_chat_completions_index,
    ),
    (
        "packages/protocol-responses/src/index.ts",
        protocol_barrels::protocol_responses_index,
    ),
    (
        "packages/provider-anthropic/src/index.ts",
        barrels::provider_anthropic_index,
    ),
    (
        "packages/provider-antigravity/src/index.ts",
        barrels::provider_antigravity_index,
    ),
    (
        "packages/provider-codex/src/index.ts",
        oauth_barrels::provider_codex_index,
    ),
    (
        "packages/provider-copilot/src/exchange.ts",
        oauth_barrels::provider_copilot_exchange,
    ),
    (
        "packages/provider-copilot/src/index.ts",
        oauth_barrels::provider_copilot_index,
    ),
    ("packages/provider-gemini/src/index.ts", barrels::provider_gemini_index),
    (
        "packages/provider-http/src/base/http-errors.ts",
        http_barrels::provider_http_base_http_errors,
    ),
    (
        "packages/provider-http/src/base/index.ts",
        http_barrels::provider_http_base_index,
    ),
    ("packages/provider-http/src/index.ts", http_barrels::provider_http_index),
    (
        "packages/provider-http/src/protocol/config.ts",
        http_barrels::provider_http_protocol_config,
    ),
    (
        "packages/provider-http/src/transport/index.ts",
        http_barrels::provider_http_transport_index,
    ),
    (
        "packages/provider-typesafe/src/index.ts",
        barrels::provider_typesafe_index,
    ),
    (
        "packages/protocol-anthropic-messages/src/internal/rust-runtime.ts",
        wire::anthropic_runtime,
    ),
    (
        "packages/protocol-anthropic-messages/src/internal/json.ts",
        wire::anthropic_json,
    ),
    (
        "packages/protocol-anthropic-messages/src/serialize.ts",
        wire::anthropic_serialize,
    ),
    (
        "packages/protocol-anthropic-messages/src/translate.ts",
        wire::anthropic_translate,
    ),
    (
        "packages/protocol-gemini-interactions/src/internal/rust-runtime.ts",
        wire::gemini_runtime,
    ),
    (
        "packages/protocol-gemini-interactions/src/internal/json.ts",
        wire::gemini_json,
    ),
    (
        "packages/protocol-gemini-interactions/src/serialize.ts",
        wire::gemini_serialize,
    ),
    (
        "packages/protocol-gemini-interactions/src/translate.ts",
        wire::gemini_translate,
    ),
    (
        "packages/protocol-openai-chat-completions/src/internal/rust-runtime.ts",
        wire::chat_runtime,
    ),
    (
        "packages/protocol-openai-chat-completions/src/serialize.ts",
        wire::chat_serialize,
    ),
    (
        "packages/protocol-responses/src/internal/rust-runtime.ts",
        wire::responses_runtime,
    ),
    (
        "packages/protocol-responses/src/internal/response-wire-contract.ts",
        wire::responses_contract,
    ),
    ("packages/protocol-responses/src/internal/json.ts", wire::responses_json),
    (
        "packages/protocol-responses/src/serialize.ts",
        wire::responses_serialize,
    ),
    (
        "packages/protocol-responses/src/translate.ts",
        wire::responses_translate,
    ),
    (
        "packages/protocol-anthropic-messages/src/protocol.ts",
        protocols::anthropic_protocol,
    ),
    (
        "packages/protocol-gemini-interactions/src/protocol.ts",
        protocols::gemini_protocol,
    ),
    (
        "packages/protocol-responses/src/protocol.ts",
        protocols::responses_protocol,
    ),
    (
        "packages/protocol-openai-chat-completions/src/protocol.ts",
        protocols::chat_protocol,
    ),
    ("packages/decision-adapter/src/async.ts", decision_adapter::async_facade),
    ("packages/decision-adapter/src/runtime.ts", decision_adapter::runtime),
    (
        "packages/protocol-anthropic-messages/src/serialize-types.ts",
        protocol_anthropic_messages::serialize_types,
    ),
    (
        "packages/protocol-openai-chat-completions/src/reasoning.ts",
        protocol_openai_chat_completions::reasoning,
    ),
    (
        "packages/protocol-responses/src/serialize-types.ts",
        protocol_responses::serialize_types,
    ),
    (
        "packages/provider-codex/src/common/store-capture.ts",
        provider_codex::common_store_capture,
    ),
    (
        "packages/provider-http/src/common/json-snapshot.ts",
        provider_http::common_json_snapshot,
    ),
    (
        "packages/provider-http/src/configurable/auth.ts",
        http_auth::configurable_auth,
    ),
    (
        "packages/provider-http/src/configurable/runtime-provider.ts",
        provider_http::configurable_runtime_provider,
    ),
    (
        "packages/provider-http/src/observation/operations.ts",
        provider_http::observation_operations,
    ),
    (
        "packages/provider-http/src/stream/types.ts",
        provider_http::stream_types,
    ),
    ("packages/provider-typesafe/src/types.ts", provider_typesafe::types),
    (
        "packages/protocol-openai-chat-completions/src/wire.ts",
        protocols::chat_wire,
    ),
    ("packages/provider-anthropic/src/rust.ts", family::anthropic_runtime),
    ("packages/provider-anthropic/src/adapter.ts", family::anthropic_adapter),
    ("packages/provider-gemini/src/rust.ts", family::gemini_runtime),
    ("packages/provider-gemini/src/adapter.ts", family::gemini_adapter),
    ("packages/provider-antigravity/src/rust.ts", family::antigravity_runtime),
    (
        "packages/protocol-openai-chat-completions/src/internal/json.ts",
        wire::chat_json,
    ),
    (
        "packages/protocol-openai-chat-completions/src/translate.ts",
        wire::chat_translate,
    ),
    (
        "packages/protocol-openai-chat-completions/src/errors.ts",
        wire_errors::chat_errors,
    ),
    (
        "packages/protocol-openai-chat-completions/src/think-tags.ts",
        wire_errors::chat_think_tags,
    ),
    (
        "packages/provider-antigravity/src/adapter.ts",
        antigravity_surface::adapter,
    ),
    ("packages/provider-antigravity/src/auth.ts", antigravity_surface::auth),
    ("packages/provider-antigravity/src/config.ts", antigravity::config),
    ("packages/provider-antigravity/src/http.ts", antigravity_surface::http),
    ("packages/provider-antigravity/src/oauth.ts", antigravity_surface::oauth),
    ("packages/provider-antigravity/src/translate.ts", antigravity::translate),
    ("packages/provider-antigravity/src/serialize.ts", antigravity::serialize),
    ("packages/provider-gemini/src/embedding.ts", embedding::gemini_embedding),
    (
        "packages/decision-adapter/src/types.ts",
        decision_adapter::question_types,
    ),
    (
        "packages/decision-adapter/src/http-dispatch.ts",
        decision_calls::http_dispatch,
    ),
    ("packages/decision-adapter/src/workflows.ts", decision_calls::workflows),
    ("packages/provider-codex/src/adapter.ts", store_adapters::codex_adapter),
    (
        "packages/provider-copilot/src/adapter.ts",
        store_adapters::copilot_adapter,
    ),
    ("packages/provider-typesafe/src/adapter.ts", provider_typesafe::adapter),
    (
        "packages/decision-adapter/src/native-provider.ts",
        decision_handles::native,
    ),
    (
        "packages/decision-adapter/src/index.ts",
        barrels::decision_adapter_index,
    ),
    ("packages/provider-http/src/base/request-log.ts", http_host::request_log),
    (
        "packages/provider-http/src/base/response-log.ts",
        http_host::response_log,
    ),
    (
        "packages/provider-http/src/protocol/definition.ts",
        http_host::definition,
    ),
    ("packages/provider-http/src/transport/session.ts", http_host::session),
    (
        "packages/provider-http/src/protocol/protocol.ts",
        http_connection::protocol,
    ),
    (
        "packages/provider-http/src/transport/connection.ts",
        http_connection::connection,
    ),
    (
        "packages/provider-http/src/transport/embedding-connection.ts",
        http_connection::embedding_connection,
    ),
    ("packages/provider-codex/src/oauth-http.ts", codex_calls::oauth_http),
    (
        "packages/provider-codex/src/adapter-options.ts",
        codex_calls::adapter_options,
    ),
    ("packages/decision-adapter/src/llm.ts", decision_handles::llm),
    ("packages/decision-adapter/src/gates.ts", decision_surface::gates),
    ("packages/decision-adapter/src/plugin.ts", decision_surface::plugin),
    (
        "packages/decision-adapter/src/validation.ts",
        decision_surface::validation,
    ),
    ("packages/decision-adapter/src/adapter.ts", decision_surface::adapter),
    ("packages/decision-adapter/src/bridge.ts", decision_surface::bridge),
    ("packages/provider-codex/src/oauth.ts", codex_oauth::oauth_facade),
    ("packages/provider-copilot/src/oauth.ts", copilot_oauth::oauth_facade),
    ("packages/provider-codex/src/oauth-device.ts", codex_effects::device),
    ("packages/provider-codex/src/oauth-refresh.ts", codex_effects::refresh),
    ("packages/provider-http/src/transport/bridge.ts", http_bridge::bridge),
    (
        "packages/provider-copilot/src/common/runtime.ts",
        provider_copilot::runtime,
    ),
    (
        "packages/provider-codex/src/adapter-types.ts",
        codex_surface::adapter_types,
    ),
    ("packages/provider-codex/src/oauth-types.ts", codex_surface::oauth_types),
    (
        "packages/provider-codex/src/image-response.ts",
        codex_surface::image_response,
    ),
    (
        "packages/provider-codex/src/common/no-follow.ts",
        codex_surface::no_follow,
    ),
    (
        "packages/provider-codex/src/adapter-build.ts",
        codex_surface::adapter_build,
    ),
    (
        "packages/provider-codex/src/common/oauth-errors.ts",
        codex_surface::oauth_errors,
    ),
    ("packages/provider-codex/src/common/runtime.ts", codex_surface::runtime),
    ("packages/provider-codex/src/usage.ts", codex_surface::usage),
    ("packages/provider-codex/src/image.ts", codex_surface::image),
    (
        "packages/provider-codex/src/adapter-auth.ts",
        codex_surface::adapter_auth,
    ),
    ("packages/provider-http/src/common/config.ts", http_surface::config),
    (
        "packages/provider-http/src/stream/config.ts",
        http_surface::stream_config,
    ),
    ("packages/provider-http/src/transport/limits.ts", http_surface::limits),
    (
        "packages/provider-http/src/configurable/connection.ts",
        http_surface::connection,
    ),
    ("packages/provider-http/src/base/transport.ts", http_surface::transport),
    (
        "packages/provider-http/src/configurable/catalog.ts",
        http_surface::catalog,
    ),
    (
        "packages/provider-http/src/common/endpoint-headers.ts",
        http_surface::endpoint_headers,
    ),
    (
        "packages/provider-http/src/transport/header-layers.ts",
        http_surface::header_layers,
    ),
    (
        "packages/provider-http/src/configurable/configuration-support.ts",
        http_surface::configuration_support,
    ),
    (
        "packages/provider-http/src/transport/credential-refresh.ts",
        http_surface::credential_refresh,
    ),
    (
        "packages/provider-http/src/transport/codec-marker.ts",
        http_surface::codec_marker,
    ),
    (
        "packages/provider-http/src/configurable/http-provider.ts",
        http_surface::http_provider,
    ),
    ("packages/provider-http/src/transport/errors.ts", http_surface::errors),
    (
        "packages/provider-http/src/base/translate-bridge.ts",
        http_surface::translate_bridge,
    ),
    ("packages/provider-http/src/common/data.ts", http_surface::data),
    (
        "packages/provider-http/src/transport/stream.ts",
        http_surface::transport_stream,
    ),
    ("packages/provider-http/src/transport/json.ts", http_surface::json),
    (
        "packages/provider-http/src/transport/operation.ts",
        http_surface::operation,
    ),
    (
        "packages/provider-http/src/common/request-path.ts",
        http_surface::request_path,
    ),
    ("packages/provider-http/src/common/failure.ts", http_more::failure),
    ("packages/provider-http/src/common/wire-body.ts", http_more::wire_body),
    (
        "packages/provider-http/src/base/context-policy.ts",
        http_more::context_policy,
    ),
    (
        "packages/provider-http/src/configurable/configuration-snapshot.ts",
        http_more::configuration_snapshot,
    ),
    ("packages/provider-http/src/common/body-merge.ts", http_more::body_merge),
    ("packages/provider-http/src/transport/policy.ts", http_more::policy),
    (
        "packages/provider-http/src/transport/http.ts",
        http_more::transport_http,
    ),
    ("packages/provider-http/src/base/http-types.ts", http_more::http_types),
    (
        "packages/provider-http/src/configurable/field-fallback.ts",
        http_more::field_fallback,
    ),
    (
        "packages/provider-http/src/base/http-adapter.ts",
        http_more::http_adapter,
    ),
    ("packages/a2a/src/common/limits.ts", a2a::limits),
    ("packages/a2a/src/common/cleanup-report.ts", a2a::cleanup_report),
    ("packages/a2a/src/internal/endpoint.ts", a2a::endpoint),
    ("packages/a2a/src/client/values.ts", a2a::values),
    ("packages/a2a/src/internal/effect.ts", a2a::effect),
    ("packages/a2a/src/internal/effect-host.ts", a2a::effect_host),
    ("packages/a2a/src/server/execution-host.ts", a2a::execution_host),
    (
        "packages/a2a/src/common/integration-operation.ts",
        a2a::integration_operation,
    ),
    ("packages/a2a/src/server/operations.ts", a2a::operations),
    ("packages/a2a/src/server/session-options.ts", a2a::session_options),
    ("packages/a2a/src/server/content.ts", a2a::content),
    ("packages/a2a/src/server/support.ts", a2a::support),
    ("packages/a2a/src/server/run-session.ts", a2a::run_session),
    ("packages/a2a/src/server/factory.ts", a2a::factory),
    ("packages/a2a/src/server/agent-card.ts", a2a::agent_card),
    ("packages/a2a/src/client/link-helpers.ts", a2a::link_helpers),
    ("packages/a2a/src/client/endpoints.ts", a2a::endpoints),
    ("packages/a2a/src/client/stream.ts", a2a::stream),
    ("packages/mcp/src/common/support-error.ts", mcp_client::support_error),
    ("packages/mcp/src/client/value-host.ts", mcp_client::value_host),
    (
        "packages/mcp/src/client/runtime-helpers.ts",
        mcp_client::runtime_helpers,
    ),
    (
        "packages/mcp/src/common/integration-operation.ts",
        mcp_client::integration_operation,
    ),
    ("packages/mcp/src/internal/effects.ts", mcp_client::effects),
    ("packages/mcp/src/client/close.ts", mcp_client::close),
    (
        "packages/mcp/src/client/connection-policy.ts",
        mcp_client::connection_policy,
    ),
    ("packages/mcp/src/client/config.ts", mcp_client::config),
    ("packages/mcp/src/client/result.ts", mcp_client::result),
    ("packages/mcp/src/client/tool-bridge.ts", mcp_client::tool_bridge),
    (
        "packages/mcp/src/client/connection-authorization.ts",
        mcp_client::connection_authorization,
    ),
    (
        "packages/mcp/src/client/connection-catalog.ts",
        mcp_client::connection_catalog,
    ),
    (
        "packages/mcp-server/src/common/integration-operation.ts",
        mcp_server_surface::integration_operation,
    ),
    (
        "packages/mcp-server/src/common/preferred-state.ts",
        mcp_server_surface::preferred_state,
    ),
    (
        "packages/mcp-server/src/server/input-schema.ts",
        mcp_server_surface::input_schema,
    ),
    (
        "packages/mcp-server/src/server/advanced-registration.ts",
        mcp_server_surface::advanced_registration,
    ),
    (
        "packages/mcp-server/src/server/advanced.ts",
        mcp_server_surface::advanced,
    ),
    ("packages/mcp-server/src/common/config.ts", mcp_server_surface::config),
    (
        "packages/observability-node/src/journal/errors.ts",
        observability_node_surface::errors,
    ),
    (
        "packages/observability-node/src/journal/write.ts",
        observability_node_surface::append_line,
    ),
    (
        "packages/observability-node/src/journal/runtime-effects.ts",
        observability_node_surface::runtime_effects,
    ),
    (
        "packages/observability-node/src/common/filesystem-effects.ts",
        observability_node_surface::filesystem_effects,
    ),
    (
        "packages/observability-node/src/journal/runtime-exporter.ts",
        observability_node_surface::runtime_exporter,
    ),
    (
        "packages/observability-node/src/journal/frame.ts",
        observability_node_surface::frame,
    ),
    (
        "packages/observability-node/src/journal/runtime-frame.ts",
        observability_node_surface::runtime_frame,
    ),
    (
        "packages/observability-node/src/journal/runtime-options.ts",
        observability_node_surface::runtime_options,
    ),
    (
        "packages/observability-node/src/journal/runtime-batch.ts",
        observability_node_surface::runtime_batch,
    ),
    (
        "packages/observability-node/src/journal/runtime-recovery.ts",
        observability_node_surface::runtime_recovery,
    ),
    (
        "packages/observability-node/src/journal/recovery.ts",
        observability_node_surface::recovery,
    ),
    (
        "packages/observability-otel/src/bridge.ts",
        observability_node_surface::otel_bridge,
    ),
    (
        "packages/observability-fetch/src/fetch-options.ts",
        observability_node_surface::fetch_options,
    ),
    (
        "packages/observability-fetch/src/fetch-transport.ts",
        observability_node_surface::fetch_transport,
    ),
    (
        "packages/mcp-node-server/src/common/evidence.ts",
        mcp_node_surface::evidence,
    ),
    (
        "packages/core/src/internal/rust-host/agent-session.ts",
        core_session_surface::agent_session,
    ),
    (
        "packages/core/src/agent/loop/schedule-driver.ts",
        core_session_surface::schedule_driver,
    ),
    ("packages/mcp-node-server/src/server/close.ts", mcp_node_surface::close),
    ("packages/mcp-node-server/src/index.ts", mcp_node_surface::index),
    (
        "packages/observability-fetch/src/fetch-exporter.ts",
        observability_node_surface::fetch_exporter,
    ),
    (
        "packages/observability-fetch/src/wait-until.ts",
        observability_node_surface::wait_until,
    ),
    (
        "packages/observability-browser/src/storage/indexeddb-support.ts",
        observability_node_surface::indexeddb_support,
    ),
    (
        "packages/observability-browser/src/storage/indexeddb-transaction.ts",
        observability_node_surface::indexeddb_transaction,
    ),
    (
        "packages/observability-browser/src/runtime/indexeddb-plugin.ts",
        observability_node_surface::indexeddb_plugin,
    ),
    (
        "packages/observability-browser/src/lifecycle/browser.ts",
        observability_node_surface::browser_lifecycle,
    ),
    (
        "packages/observability-node/src/lifecycle.ts",
        observability_node_surface::node_lifecycle,
    ),
    (
        "packages/core/src/composition/delivery/batch.ts",
        core_surface_facades::delivery_batch,
    ),
    (
        "packages/core/src/composition/agent/policy.ts",
        core_surface_facades::agent_policy,
    ),
    (
        "packages/core/src/composition/tool-source/program-host.ts",
        core_surface_facades::program_host,
    ),
    (
        "packages/core/src/composition/embedding/usage-host.ts",
        core_surface_facades::embedding_usage,
    ),
    (
        "packages/core/src/internal/rust-host/team-board.ts",
        core_surface_facades::team_board,
    ),
    (
        "packages/core/src/agent/tool/code-mode.ts",
        core_glue_facades::code_mode,
    ),
    (
        "packages/core/src/agent/skill/catalog-entries.ts",
        core_glue_facades::catalog_entries,
    ),
    (
        "packages/core/src/agent/accounting/usage.ts",
        core_glue_facades::accounting_usage,
    ),
    (
        "packages/core/src/agent/team/managed-scheduling-host.ts",
        core_glue_facades::managed_scheduling,
    ),
    (
        "packages/core/src/agent/team/team-results.ts",
        core_glue_facades::team_results,
    ),
    (
        "packages/core/src/composition/queue/select-batch.ts",
        composition_helpers::select_batch,
    ),
    (
        "packages/core/src/composition/embedding/manager-options.ts",
        composition_helpers::embedding_manager_options,
    ),
    (
        "packages/core/src/composition/embedding/cache-host.ts",
        composition_helpers::embedding_cache_host,
    ),
    (
        "packages/core/src/composition/embedding/limiter-host.ts",
        composition_helpers::embedding_limiter_host,
    ),
    (
        "packages/core/src/composition/team/options.ts",
        composition_helpers::team_options,
    ),
    (
        "packages/core/src/internal/rust-host/errors.ts",
        host_helpers::host_errors,
    ),
    (
        "packages/core/src/internal/rust-host/observation-error.ts",
        host_helpers::host_observation_error,
    ),
    (
        "packages/core/src/runtime/registry-support.ts",
        host_helpers::registry_support,
    ),
    (
        "packages/core/src/primitives/json-snapshot.ts",
        host_helpers::json_snapshot,
    ),
    (
        "packages/core/src/composition/provider/model-selection.ts",
        composition_helpers::model_selection,
    ),
    (
        "packages/core/src/internal/rust-host/error-facts.ts",
        host_helpers::error_facts,
    ),
    (
        "packages/core/src/agent/accounting/usage-rollup.ts",
        host_helpers::usage_rollup,
    ),
    (
        "packages/core/src/composition/agent/native-event.ts",
        composition_helpers::native_event,
    ),
    ("packages/core/src/agent/hooks/session.ts", instances::hook_session),
    ("packages/core/src/agent/tool/registry.ts", instances::tool_registry),
    ("packages/core/src/agent/loop/program-host.ts", instances::program_host),
    ("packages/core/src/agent/loop/slot-host.ts", instances::slot_host),
    (
        "packages/core/src/composition/delivery/staging.ts",
        instances::delivery_staging,
    ),
    (
        "packages/core/src/internal/rust-host/team-composition.ts",
        host_helpers::team_composition,
    ),
    ("packages/core/src/agent/loop/tool-stages.ts", instances::tool_stages),
    (
        "packages/core/src/agent/tool/pipeline-support.ts",
        instances::pipeline_support,
    ),
    ("packages/core/src/agent/team/managed-lead.ts", instances::managed_lead),
    (
        "packages/core/src/composition/identity/agent.ts",
        composition_helpers::agent_identity,
    ),
    (
        "packages/core/src/runtime/model-input-policy.ts",
        host_helpers::model_input_policy,
    ),
    (
        "packages/core/src/composition/observation/final-report.ts",
        composition_helpers::final_report,
    ),
    (
        "packages/core/src/internal/rust-host/team-arguments.ts",
        host_helpers::team_arguments,
    ),
    (
        "packages/core/src/internal/rust-host/mode-interceptors.ts",
        host_helpers::mode_interceptors,
    ),
    (
        "packages/core/src/internal/rust-host/agent-hook-registry.ts",
        instances::hook_registry,
    ),
    (
        "packages/core/src/agent/team/managed-roles.ts",
        host_helpers::managed_roles,
    ),
    (
        "packages/core/src/agent/mode/support/validation.ts",
        host_helpers::mode_validation,
    ),
    (
        "packages/core/src/internal/rust-host/agent-task.ts",
        host_helpers::agent_task,
    ),
    (
        "packages/core/src/agent/loop/turn/program-sections.ts",
        host_helpers::program_sections,
    ),
    (
        "packages/core/src/agent/loop/turn/work-clock.ts",
        host_helpers::work_clock,
    ),
    (
        "packages/core/src/composition/preflight.ts",
        composition_helpers::capability_preflight,
    ),
    (
        "packages/core/src/composition/embedding/preflight-host.ts",
        composition_helpers::embedding_preflight_host,
    ),
    (
        "packages/core/src/composition/embedding/plugin-host.ts",
        composition_helpers::embedding_plugin_host,
    ),
    (
        "packages/core/src/composition/memory/definition.ts",
        composition_helpers::memory_definition,
    ),
    (
        "packages/core/src/composition/tool-source/definition.ts",
        composition_helpers::tool_source_definition,
    ),
    (
        "packages/core/src/agent/mode/support/control-catalog.ts",
        agent_helpers::control_catalog,
    ),
    (
        "packages/core/src/agent/mode/support/policy.ts",
        agent_helpers::mode_policy,
    ),
    (
        "packages/core/src/agent/mode/mode-catalog.ts",
        agent_helpers::mode_catalog,
    ),
    (
        "packages/core/src/agent/loop/descriptor-host.ts",
        agent_helpers::loop_descriptor_host,
    ),
    (
        "packages/core/src/agent/loop/retry-host.ts",
        agent_helpers::loop_retry_host,
    ),
    (
        "packages/core/src/agent/loop/output-host.ts",
        agent_helpers::loop_output_host,
    ),
    (
        "packages/core/src/agent/memory/context-optimizer-support.ts",
        agent_helpers::optimizer_support,
    ),
    ("packages/core/src/agent/loop/turn/hooks.ts", agent_helpers::turn_hooks),
    (
        "packages/observability-node/src/journal-export.ts",
        entry_barrels::node_journal_export,
    ),
    (
        "packages/observability-node/src/diagnostic.ts",
        entry_barrels::node_diagnostic,
    ),
    (
        "packages/observability-browser/src/index.ts",
        entry_barrels::browser_index,
    ),
    ("packages/observability-otel/src/index.ts", entry_barrels::otel_index),
    ("packages/observability-fetch/src/index.ts", entry_barrels::fetch_index),
    (
        "packages/core/src/internal/rust-host/agent-session-idle-state.ts",
        session_helpers::idle_state,
    ),
    (
        "packages/core/src/internal/rust-host/agent-session-accounting.ts",
        session_helpers::accounting,
    ),
    (
        "packages/core/src/internal/rust-host/session-lease.ts",
        session_helpers::lease,
    ),
    (
        "packages/core/src/agent/skill/provider/config.ts",
        config_constants::skill_provider,
    ),
    (
        "packages/core/src/agent/accounting/delivery/config.ts",
        config_constants::delivery,
    ),
    (
        "packages/core/src/agent/accounting/delivery/data.ts",
        config_constants::delivery_data,
    ),
    ("packages/core/src/agent/context/section.ts", context_section::section),
    (
        "packages/testkit/src/provider/copilot/frames.ts",
        testkit_copilot::frames_module,
    ),
    (
        "packages/testkit/src/provider/copilot/generation.ts",
        testkit_copilot::generation_module,
    ),
    (
        "packages/testkit/src/provider/copilot/index.ts",
        testkit_copilot::index_module,
    ),
    (
        "packages/testkit/src/provider/copilot/exchange-config.ts",
        testkit_copilot::exchange_config,
    ),
    (
        "packages/testkit/src/provider/embedding/case-support.ts",
        testkit_embedding::case_support,
    ),
    (
        "packages/core/src/agent/history/image-retention.ts",
        image_retention::host,
    ),
    (
        "packages/core/src/composition/agent/session-binding.ts",
        agent_binding::session_binding,
    ),
    (
        "packages/core/src/agent/team/team-control-plane-host.ts",
        team_control_plane::host,
    ),
    (
        "packages/core/src/agent/define/instructions.ts",
        forwarders::define_instructions,
    ),
    (
        "packages/core/src/agent/tool/permission.ts",
        forwarders::tool_permission,
    ),
    (
        "packages/testkit/src/provider/copilot/exchange.ts",
        forwarders::testkit_copilot_exchange,
    ),
    (
        "packages/core/src/agent/tool/rust-tool-timer.ts",
        forwarders::rust_tool_timer,
    ),
    (
        "packages/core/src/agent/memory/accounting-binding.ts",
        forwarders::accounting_binding,
    ),
    (
        "packages/core/src/agent/skill/provider/context.ts",
        forwarders::skill_provider_context,
    ),
    (
        "packages/core/src/agent/mode/support/instructions.ts",
        forwarders::mode_instructions,
    ),
    (
        "packages/core/src/agent/skill/activation-policy.ts",
        forwarders::skill_activation_policy,
    ),
    (
        "packages/core/src/agent/loop/schedule-action.ts",
        forwarders::schedule_action,
    ),
    (
        "packages/core/src/agent/accounting/common.ts",
        forwarders::accounting_common,
    ),
    (
        "packages/core/src/agent/loop/turn/request-round.ts",
        forwarders::turn_request_round,
    ),
    (
        "packages/core/src/agent/loop/turn/usage-stop.ts",
        forwarders::turn_usage_stop,
    ),
    (
        "packages/core/src/composition/agent/public-event.ts",
        forwarders::public_event,
    ),
    ("packages/core/src/agent/loop/turn/common.ts", forwarders::turn_common),
    ("packages/core/src/agent/tool/schema.ts", forwarders::tool_schema),
    ("packages/core/src/agent/history/input-work.ts", forwarders::input_work),
    (
        "packages/core/src/agent/loop/turn/step-projection.ts",
        forwarders::step_projection,
    ),
    (
        "packages/core/src/agent/loop/turn/validation.ts",
        forwarders::verbatim_core_agent_loop_turn_validation,
    ),
    (
        "packages/core/src/agent/accounting/delivery/accounting-data.ts",
        forwarders::verbatim_core_agent_accounting_delivery_accounting_data,
    ),
    (
        "packages/core/src/agent/mode/glue.ts",
        forwarders::verbatim_core_agent_mode_glue,
    ),
    (
        "packages/core/src/agent/team/team-runtime.ts",
        forwarders::verbatim_core_agent_team_team_runtime,
    ),
    (
        "packages/observability-node/src/journal/runtime-store.ts",
        forwarders::verbatim_observability_node_journal_runtime_store,
    ),
    (
        "packages/observability-node/src/journal/private-types.ts",
        forwarders::verbatim_observability_node_journal_private_types,
    ),
    (
        "packages/core/src/agent/tool/definition.ts",
        forwarders::verbatim_core_agent_tool_definition,
    ),
    (
        "packages/core/src/agent/mode/run-agent-contract.ts",
        forwarders::verbatim_core_agent_mode_run_agent_contract,
    ),
    (
        "packages/core/src/agent/team/rust-progress-host.ts",
        forwarders::verbatim_core_agent_team_rust_progress_host,
    ),
    (
        "packages/core/src/agent/memory/compaction-config.ts",
        forwarders::verbatim_core_agent_memory_compaction_config,
    ),
    (
        "packages/observability-browser/src/internal/rust-runtime.ts",
        forwarders::verbatim_observability_browser_rust_runtime,
    ),
    (
        "packages/observability-fetch/src/rust-runtime.ts",
        forwarders::verbatim_observability_fetch_rust_runtime,
    ),
    (
        "packages/observability-otel/src/rust-runtime.ts",
        forwarders::verbatim_observability_otel_rust_runtime,
    ),
    (
        "packages/auth-node/src/copilot-cli.ts",
        forwarders::verbatim_auth_node_copilot_cli,
    ),
    (
        "packages/auth-node/src/antigravity-cli.ts",
        forwarders::verbatim_auth_node_antigravity_cli,
    ),
    ("packages/auth-node/src/cli.ts", forwarders::verbatim_auth_node_cli),
    (
        "packages/auth-node/src/antigravity-browser.ts",
        forwarders::verbatim_auth_node_antigravity_browser,
    ),
    ("packages/core/src/agent/loop/admission.ts", forwarders::tool_admission),
    ("packages/core/src/agent/team/team-slots.ts", forwarders::team_slots),
    ("packages/core/src/platform/adapter.ts", forwarders::platform_adapter),
    (
        "packages/core/src/agent/loop/turn/dispatch-preparation.ts",
        forwarders::dispatch_preparation,
    ),
    (
        "packages/core/src/composition/logging/integration.ts",
        forwarders::integration_evidence,
    ),
    (
        "packages/core/src/composition/lifecycle/bounded.ts",
        forwarders::bounded_call,
    ),
    (
        "packages/core/src/internal/rust-host/capability-facts.ts",
        forwarders::capability_facts,
    ),
    (
        "packages/core/src/composition/provider/activation.ts",
        forwarders::provider_activation,
    ),
    (
        "packages/core/src/composition/embedding/activation-host.ts",
        forwarders::embedding_activation_host,
    ),
    (
        "packages/core/src/composition/embedding/activation.ts",
        forwarders::embedding_activation,
    ),
    ("packages/auth-node/src/cli-usage.ts", forwarders::cli_usage),
    (
        "packages/core/src/internal/rust-host/agent-session-outstanding-input.ts",
        forwarders::outstanding_input,
    ),
    (
        "packages/core/src/composition/common/errors.ts",
        forwarders::construction_errors,
    ),
    (
        "packages/core/src/internal/rust-host/observation-companion.ts",
        forwarders::observation_companion,
    ),
    (
        "packages/core/src/internal/rust-host/team-signals.ts",
        forwarders::team_signals,
    ),
    (
        "packages/core/src/agent/team/managed-cancellation.ts",
        forwarders::managed_cancellation,
    ),
    (
        "packages/core/src/agent/loop/tool-call-host.ts",
        forwarders::tool_call_host,
    ),
    (
        "packages/core/src/agent/memory/compaction-state.ts",
        forwarders::compaction_state,
    ),
    (
        "packages/core/src/agent/loop/turn/model-round.ts",
        forwarders::model_round,
    ),
    (
        "packages/core/src/agent/tool/evidence-reducer.ts",
        forwarders::evidence_reducer,
    ),
    (
        "packages/core/src/agent/loop/turn/model-request-boundary.ts",
        forwarders::model_request_boundary,
    ),
    (
        "packages/core/src/agent/team/team-observation-internal.ts",
        forwarders::team_observation_internal,
    ),
    (
        "packages/core/src/agent/tool/program-waits.ts",
        forwarders::program_waits,
    ),
    (
        "packages/core/src/agent/loop/turn/report-budget.ts",
        forwarders::report_budget,
    ),
    (
        "packages/core/src/agent/loop/turn/final-round.ts",
        forwarders::final_round,
    ),
    (
        "packages/core/src/agent/mode/run-agent-hooks.ts",
        forwarders::run_agent_hooks,
    ),
    (
        "packages/core/src/agent/mode/run-agent-progress.ts",
        forwarders::run_agent_progress,
    ),
    ("packages/code-mode-quickjs/src/index.ts", forwarders::quickjs_index),
    ("packages/auth-node/src/codex-browser.ts", forwarders::codex_browser),
    (
        "packages/observability-browser/src/storage/indexeddb-exporter.ts",
        forwarders::indexeddb_exporter,
    ),
    (
        "packages/observability-node/src/journal/runtime-io.ts",
        forwarders::runtime_io,
    ),
    (
        "packages/auth-node/src/antigravity-store.ts",
        forwarders::antigravity_store,
    ),
    (
        "packages/core/src/agent/tool/program-exposure.ts",
        forwarders::program_exposure,
    ),
    ("packages/core/src/agent/history/project.ts", forwarders::project),
    (
        "packages/core/src/agent/memory/context-observations.ts",
        forwarders::context_observations,
    ),
    ("packages/core/src/agent/skill/tools.ts", forwarders::skill_tools),
    (
        "packages/core/src/agent/team/team-progress-internal.ts",
        forwarders::team_progress_internal,
    ),
    ("packages/observability-node/src/journal.ts", forwarders::node_journal),
    ("packages/core/src/agent/memory/memory.ts", forwarders::memory),
    ("packages/core/src/agent/define/session.ts", forwarders::session),
    ("packages/core/src/agent/tool/nested.ts", forwarders::nested),
    (
        "packages/core/src/agent/tool/program-results.ts",
        forwarders::program_results,
    ),
    (
        "packages/core/src/agent/team/managed-worker-host.ts",
        forwarders::managed_worker_host,
    ),
    ("packages/core/src/agent/team/team-support.ts", forwarders::team_support),
    ("packages/a2a/src/server/types.ts", forwarders::a2a_server_types),
    (
        "packages/core/src/composition/agent/definition.ts",
        forwarders::composition_agent_definition,
    ),
    ("packages/core/src/composition/startup.ts", forwarders::startup),
    ("packages/observability-node/src/index.ts", forwarders::node_index),
    ("packages/core/src/agent/team/index.ts", forwarders::team_index),
    (
        "packages/core/src/agent/team/managed-batch-host.ts",
        forwarders::managed_batch_host,
    ),
    (
        "packages/core/src/agent/team/team-internal.ts",
        forwarders::team_internal,
    ),
    (
        "packages/core/src/agent/team/managed-join-host.ts",
        forwarders::managed_join_host,
    ),
    (
        "packages/core/src/agent/team/rust-input-host.ts",
        forwarders::rust_input_host,
    ),
    ("packages/core/src/agent/tool/approval.ts", forwarders::approval),
    ("packages/core/src/agent/mode/user-input.ts", forwarders::user_input),
    (
        "packages/observability-node/src/diagnostic/request-logger.ts",
        forwarders::request_logger,
    ),
    (
        "packages/core/src/agent/mode/support/user-input-contract.ts",
        agent_helpers::user_input_contract,
    ),
    (
        "packages/core/src/agent/mode/run-agent-setup.ts",
        agent_helpers::run_agent_setup,
    ),
    (
        "packages/core/src/agent/skill/catalog-diagnostics.ts",
        agent_helpers::catalog_diagnostics,
    ),
    (
        "packages/core/src/agent/memory/compaction-budget.ts",
        agent_helpers::compaction_budget,
    ),
    (
        "packages/core/src/agent/tool/output-budget/token-budget.ts",
        agent_helpers::token_budget,
    ),
    (
        "packages/core/src/agent/team/managed-history.ts",
        agent_helpers::managed_history,
    ),
    (
        "packages/core/src/agent/team/managed-outcomes.ts",
        team_helpers::managed_outcomes,
    ),
    ("packages/core/src/agent/team/common.ts", team_helpers::common),
    (
        "packages/core/src/agent/team/validation-bridge.ts",
        team_helpers::validation_bridge,
    ),
    (
        "packages/core/src/agent/team/managed-validation.ts",
        team_helpers::managed_validation,
    ),
    (
        "packages/core/src/agent/team/team-result-claims.ts",
        team_helpers::team_result_claims,
    ),
    (
        "packages/core/src/agent/team/collaboration-notifications.ts",
        team_helpers::collaboration_notifications,
    ),
    (
        "packages/core/src/agent/team/collaboration-tools.ts",
        team_helpers::collaboration_tools,
    ),
    (
        "packages/core/src/agent/team/collaboration-board.ts",
        team_helpers::collaboration_board,
    ),
    (
        "packages/core/src/agent/team/managed-spawn-queue.ts",
        team_helpers::managed_spawn_queue,
    ),
    (
        "packages/core/src/agent/team/managed-tool-input.ts",
        team_helpers::managed_tool_input,
    ),
    (
        "packages/core/src/agent/team/managed-batch-coverage.ts",
        team_helpers::managed_batch_coverage,
    ),
    (
        "packages/core/src/agent/team/managed-capabilities.ts",
        team_helpers::managed_capabilities,
    ),
    (
        "packages/core/src/agent/team/team-instructions.ts",
        team_helpers::team_instructions,
    ),
    (
        "packages/core/src/agent/team/managed-batch-payload.ts",
        team_helpers::managed_batch_payload,
    ),
    (
        "packages/core/src/agent/team/managed-reports.ts",
        team_helpers::managed_reports,
    ),
    (
        "packages/core/src/agent/team/team-lifecycle.ts",
        team_helpers::team_lifecycle,
    ),
    (
        "packages/core/src/agent/team/managed-progress-tool.ts",
        team_helpers::managed_progress_tool,
    ),
    (
        "packages/core/src/agent/team/managed-progress.ts",
        team_helpers::managed_progress,
    ),
    ("packages/core/src/agent/team/team-tools.ts", team_helpers::team_tools),
    (
        "packages/core/src/agent/team/team-observation.ts",
        team_helpers::team_observation,
    ),
    (
        "packages/core/src/agent/accounting/ledger-support.ts",
        core_glue_facades::ledger_support,
    ),
    (
        "packages/core/src/agent/skill/definition.ts",
        core_glue_facades::skill_definition,
    ),
    (
        "packages/core/src/agent/team/managed-lazy-tools.ts",
        core_glue_facades::managed_lazy_tools,
    ),
    (
        "packages/core/src/agent/team/managed-controls.ts",
        core_glue_facades::managed_controls,
    ),
    (
        "packages/core/src/agent/memory/compaction-content.ts",
        core_glue_facades::compaction_content,
    ),
    (
        "packages/core/src/agent/history/event-metadata.ts",
        core_glue_facades::event_metadata,
    ),
    (
        "packages/core/src/agent/team/team-delivery.ts",
        core_glue_facades::team_delivery,
    ),
    (
        "packages/core/src/agent/mode/support/completion.ts",
        core_glue_more::mode_completion,
    ),
    (
        "packages/core/src/agent/skill/provider/definition.ts",
        core_glue_more::skill_provider_definition,
    ),
    (
        "packages/core/src/agent/loop/tool-result-host.ts",
        core_glue_more::tool_result_host,
    ),
    (
        "packages/core/src/agent/tool/output-schema-tree.ts",
        core_glue_more::output_schema_tree,
    ),
    (
        "packages/core/src/agent/memory/memory-render.ts",
        core_glue_more::memory_render,
    ),
    (
        "packages/core/src/agent/team/rust-observation-host.ts",
        core_glue_more::rust_observation_host,
    ),
    (
        "packages/core/src/agent/loop/turn/request-retry.ts",
        core_glue_more::request_retry,
    ),
    (
        "packages/core/src/agent/team/team-mailbox.ts",
        core_glue_more::team_mailbox,
    ),
    (
        "packages/core/src/agent/memory/summary-replay-windows.ts",
        core_glue_more::summary_replay_windows,
    ),
    (
        "packages/core/src/agent/tool/output-budget/read-tool.ts",
        core_glue_more::read_spill_tool,
    ),
    (
        "packages/core/src/agent/skill/tool-helpers.ts",
        core_glue_more::skill_tool_helpers,
    ),
    (
        "packages/core/src/agent/tool/program-grant.ts",
        core_glue_more::program_grant,
    ),
    (
        "packages/core/src/agent/mode/support/marker.ts",
        core_glue_more::mode_marker,
    ),
    (
        "packages/core/src/agent/memory/token-estimator.ts",
        core_glue_more::token_estimator,
    ),
    (
        "packages/core/src/agent/memory/compaction-checkpoint.ts",
        core_glue_more::compaction_checkpoint,
    ),
    (
        "packages/core/src/agent/memory/compaction-summary.ts",
        core_glue_more::compaction_summary,
    ),
    (
        "packages/core/src/agent/memory/tool-prune-windows.ts",
        core_glue_more::tool_prune_windows,
    ),
    (
        "packages/core/src/agent/history/assistant-tool-ids.ts",
        core_glue_more::assistant_tool_ids,
    ),
    (
        "packages/core/src/agent/skill/catalog-revision.ts",
        core_glue_more::catalog_revision,
    ),
    (
        "packages/core/src/runtime/model-metadata.ts",
        core_glue_more::model_metadata,
    ),
    ("packages/provider-codex/src/standalone.ts", codex_more::standalone),
    ("packages/provider-codex/src/auth.ts", codex_more::auth),
    ("packages/provider-codex/src/catalog.ts", codex_more::catalog),
    ("packages/provider-codex/src/image-tool.ts", codex_more::image_tool),
    ("packages/provider-codex/src/oauth-store.ts", codex_more::oauth_store),
    (
        "packages/provider-codex/src/common/response-media.ts",
        codex_more::response_media,
    ),
    (
        "packages/provider-codex/src/oauth-browser.ts",
        codex_more::oauth_browser,
    ),
    ("packages/provider-codex/src/usage-parse.ts", codex_more::usage_parse),
    (
        "packages/provider-copilot/src/common/errors.ts",
        copilot_support::errors,
    ),
    (
        "packages/provider-copilot/src/oauth-support.ts",
        copilot_support::oauth_support,
    ),
    (
        "packages/provider-copilot/src/adapter-auth.ts",
        copilot_support::adapter_auth,
    ),
    ("packages/provider-copilot/src/catalog.ts", copilot_support::catalog),
    (
        "packages/provider-copilot/src/adapter-fetch.ts",
        copilot_support::adapter_fetch,
    ),
    ("packages/provider-copilot/src/auth.ts", copilot_flows::auth),
    (
        "packages/provider-copilot/src/exchange-operation.ts",
        copilot_flows::exchange_operation,
    ),
    (
        "packages/provider-copilot/src/common/no-follow.ts",
        copilot_flows::no_follow,
    ),
    ("packages/provider-copilot/src/oauth-poll.ts", copilot_flows::oauth_poll),
    ("packages/provider-copilot/src/router.ts", copilot_flows::router),
    ("packages/provider-copilot/src/token.ts", copilot_flows::token),
    (
        "packages/provider-copilot/src/adapter-build.ts",
        copilot_flows::adapter_build,
    ),
    (
        "packages/provider-copilot/src/common/error-codes.ts",
        copilot_types::error_codes,
    ),
    (
        "packages/provider-copilot/src/common/identity.ts",
        copilot_types::identity,
    ),
    (
        "packages/provider-copilot/src/catalog-types.ts",
        copilot_types::catalog_types,
    ),
    (
        "packages/provider-copilot/src/exchange-types.ts",
        copilot_types::exchange_types,
    ),
    (
        "packages/provider-copilot/src/adapter-types.ts",
        copilot_types::adapter_types,
    ),
    (
        "packages/provider-copilot/src/oauth-types.ts",
        copilot_types::oauth_types,
    ),
    (
        "packages/provider-copilot/src/common/http.ts",
        copilot_calls::common_http,
    ),
    (
        "packages/provider-copilot/src/common/bridge-http.ts",
        copilot_calls::bridge_http,
    ),
    (
        "packages/provider-copilot/src/dual-protocol.ts",
        copilot_calls::dual_protocol,
    ),
    (
        "packages/provider-copilot/src/token-cache.ts",
        copilot_calls::token_cache,
    ),
    (
        "packages/provider-copilot/src/common/store-capture.ts",
        copilot_calls::store_capture,
    ),
    (
        "packages/provider-copilot/src/catalog-options.ts",
        copilot_calls::catalog_options,
    ),
    (
        "packages/provider-copilot/src/exchange-response.ts",
        copilot_calls::exchange_response,
    ),
    (
        "packages/provider-copilot/src/oauth-errors.ts",
        copilot_calls::oauth_errors,
    ),
    ("packages/provider-copilot/src/oauth-http.ts", copilot_calls::oauth_http),
];
