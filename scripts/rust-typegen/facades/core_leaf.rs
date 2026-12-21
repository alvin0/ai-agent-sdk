use super::Registry;

#[path = "core_leaf/async_ops.rs"]
mod async_ops;

#[path = "core_leaf/barrels.rs"]
mod barrels;
#[path = "core_leaf/bus.rs"]
mod bus;
#[path = "core_leaf/bus_queue.rs"]
mod bus_queue;
#[path = "core_leaf/bus_views.rs"]
mod bus_views;
#[path = "core_leaf/capability.rs"]
mod capability;
#[path = "core_leaf/capability_data.rs"]
mod capability_data;
#[path = "../../../rust/core/src/leaf/constants.rs"]
mod constants;
#[path = "core_leaf/contract.rs"]
mod contract;
#[path = "core_leaf/diagnostics.rs"]
mod diagnostics;
#[path = "core_leaf/drain.rs"]
mod drain;
#[path = "core_leaf/error_class.rs"]
mod error_class;
#[path = "core_leaf/errors.rs"]
mod errors;
#[path = "core_leaf/exporters.rs"]
mod exporters;
#[path = "core_leaf/forward.rs"]
mod forward;
#[path = "core_leaf/handle.rs"]
mod handle;
#[path = "core_leaf/http.rs"]
mod http;
#[path = "core_leaf/message.rs"]
mod message;
#[path = "core_leaf/observation.rs"]
mod observation;
#[path = "core_leaf/observation_context.rs"]
mod observation_context;
#[path = "core_leaf/platform.rs"]
mod platform;
#[path = "core_leaf/primitives.rs"]
mod primitives;
#[path = "core_leaf/records.rs"]
mod records;
#[path = "core_leaf/stream.rs"]
mod stream;
#[path = "core_leaf/text_bridge.rs"]
mod text_bridge;
#[path = "core_leaf/weak.rs"]
mod weak;

pub(super) const OUTPUTS: Registry = &[
    ("packages/core/src/async/settlement.ts", async_ops::settlement),
    ("packages/core/src/capability/common/config.ts", capability_data::config),
    ("packages/core/src/capability/common/data.ts", capability_data::data),
    ("packages/core/src/observability/exporters.ts", exporters::emit),
    ("packages/core/src/observability/bus-queue.ts", bus_queue::emit),
    ("packages/core/src/stream/admission.ts", stream::admission),
    ("packages/core/src/stream/idle-timer.ts", stream::idle_timer),
    ("packages/core/src/stream/block-projection.ts", stream::block_projection),
    ("packages/core/src/errors/diagnostic-code.ts", diagnostics::code),
    ("packages/core/src/errors/thrown-value.ts", diagnostics::thrown_value),
    ("packages/core/src/primitives/never.ts", primitives::never),
    ("packages/core/src/primitives/release.ts", primitives::release),
    ("packages/core/src/http/attribution.ts", http::attribution),
    ("packages/core/src/observation/context.ts", observation_context::context),
    ("packages/core/src/errors/capability-identity.ts", errors::identity),
    (
        "packages/core/src/platform/capability-operation.ts",
        capability::capability,
    ),
    ("packages/core/src/stream/text-accumulator.ts", stream::text_accumulator),
    ("packages/core/src/contract/tool.ts", contract::tool),
    ("packages/core/src/observability/projections.ts", bus_views::projections),
    ("packages/core/src/http/api-key.ts", http::key),
    ("packages/core/src/message/detached.ts", weak::message),
    ("packages/core/src/observation/port.ts", observation::port),
    ("packages/core/src/observation/usage-report-rows.ts", weak::usage),
    ("packages/core/src/platform/logger-platform.ts", weak::platform),
    ("packages/core/src/logging/types.ts", records::closed_logger),
    ("packages/core/src/support-safe/error.ts", records::support_safe),
    ("packages/core/src/primitives/version.ts", primitives::version),
    ("packages/core/src/errors/agent-sdk-error.ts", errors::agent),
    ("packages/core/src/errors/model-error.ts", errors::model),
    ("packages/core/src/errors/failure.ts", errors::failure),
    ("packages/core/src/observation/report.ts", errors::report),
    ("packages/core/src/plugin/provider-plugin.ts", errors::plugin),
    ("packages/core/src/observability/bus-helpers.ts", bus::helpers),
    ("packages/core/src/observability/bus.ts", bus::bus),
    ("packages/core/src/observability/logger.ts", bus_views::logger),
    ("packages/core/src/observability/bus-delivery.ts", bus::delivery),
    ("packages/core/src/primitives/background-drain.ts", drain::emit),
    ("packages/core/src/platform/resources.ts", platform::resources),
    ("packages/core/src/platform/config.ts", platform::config),
    ("packages/core/src/contract/retry-policy.ts", contract::retry),
    ("packages/core/src/stream/assembler.ts", stream::assembler),
    ("packages/core/src/primitives/brand.ts", primitives::brand),
    ("packages/core/src/primitives/json.ts", primitives::json),
    ("packages/core/src/primitives/utf8.ts", primitives::utf8),
    ("packages/core/src/observation/boundaries.ts", observation::boundaries),
    ("packages/core/src/observation/event.ts", observation::event),
    (
        "packages/core/src/observation/privacy-keys.ts",
        observation::privacy_keys,
    ),
    ("packages/core/src/observation/privacy.ts", observation::privacy),
    ("packages/core/src/observation/usage.ts", observation::usage),
    (
        "packages/core/src/observation/usage-counter-runtime.ts",
        observation::decode_usage,
    ),
    (
        "packages/core/src/observation/usage-coverage-policy.ts",
        observation::coverage,
    ),
    ("packages/core/src/contract/call-config.ts", contract::call_config),
    ("packages/core/src/contract/adapter.ts", contract::adapter),
    ("packages/core/src/contract/output-format.ts", contract::output_format),
    ("packages/core/src/message/message.ts", message::message),
    ("packages/core/src/message/projection.ts", message::projection),
    ("packages/core/src/primitives/index.ts", barrels::primitives),
    ("packages/core/src/errors/index.ts", barrels::errors),
    ("packages/core/src/message/index.ts", barrels::message),
    ("packages/core/src/stream/index.ts", barrels::stream),
    ("packages/core/src/contract/index.ts", barrels::contract),
    ("packages/core/src/observation/index.ts", barrels::observation),
    ("packages/core/src/observability/index.ts", barrels::observability),
    ("packages/core/src/plugin/index.ts", barrels::plugin),
    ("packages/core/src/async/index.ts", barrels::async_exports),
    ("packages/core/src/http/index.ts", barrels::http),
    ("packages/core/src/provider.ts", barrels::provider),
    ("packages/core/src/observability/privacy.ts", barrels::privacy),
];
