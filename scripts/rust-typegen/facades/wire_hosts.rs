//! Specialized boundary modules. Opaque objects, iterators and I/O stay in the host.
use super::{Module, Registry, constants_shape, quote};

mod flags;
mod items;
mod media;
mod options;
mod settings;
mod signals;
mod slots;
mod sse;
mod workers;

pub(super) const OUTPUTS: Registry = &[
    ("packages/provider-http/src/stream/packet.ts", sse::emit),
    ("packages/provider-copilot/src/option-reads.ts", options::emit),
    ("packages/core/src/primitives/graph-flags.ts", flags::emit),
    (
        "packages/protocol-openai-chat-completions/src/internal/media.ts",
        media::chat,
    ),
    ("packages/a2a/src/client/media.ts", media::link),
    (
        "packages/protocol-openai-chat-completions/src/internal/slot-output.ts",
        slots::outputs,
    ),
    ("packages/code-mode-quickjs/src/worker-sync.mjs", workers::blocking),
    ("packages/code-mode-quickjs/src/worker-async.mjs", workers::queued),
    ("packages/core/src/embedding/item-scan.ts", items::scans),
    ("packages/provider-http/src/transport/http-race.ts", signals::http),
    ("packages/a2a/src/internal/race.ts", signals::a2a),
    ("packages/observability-node/src/journal/config.ts", settings::journal),
    ("packages/testkit/src/provider/config.ts", settings::provider),
    ("packages/testkit/src/provider/embedding/config.ts", settings::embedding),
];
