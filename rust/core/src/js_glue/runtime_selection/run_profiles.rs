//! Run-wide capability decisions. Resolve the finite host facts in Rust and
//! share the immutable rows between turns, including managed child runs.
//! The live registry is probed only for the capabilities in the publication.
use crate::run_engine::host_plan::{effect_entry, model_entry};
use serde_json::json;
use std::sync::OnceLock;

fn effect_profile(bits: u32) -> serde_json::Value {
    let entry = effect_entry(bits);
    json!({
        "ownContext": entry.own_context,
        "bindLogger": entry.bind_logger,
        "batch":entry.batch,
        "progress":entry.progress.map_or_else(||json!(false),serde_json::Value::from),
        "measure":entry.measure,
        "observe":entry.observe,
    })
}

// Only direct transport is sensitive to invocation context. Both presence
// facts exclude that route, so the host stops reading at the first live one.
fn model_profile(base: u32) -> serde_json::Value {
    let route = |bits| json!({"adapter": bits & 1u32 != 0, "transport": bits & 2u32 != 0});
    let clear = model_entry(base);
    let observed = model_entry(base | 8);
    debug_assert_eq!(observed, model_entry(base | 16));
    let context: &[&str] = if clear == observed {
        &[]
    } else {
        &["observation", "scope"]
    };
    json!({"context": context, "routes": [route(clear), route(observed)]})
}

pub(super) fn profiles() -> &'static str {
    static PACKET: OnceLock<String> = OnceLock::new();
    PACKET.get_or_init(|| {
        let effect = (0..128).map(effect_profile).collect::<Vec<_>>();
        let model = (0..8).map(model_profile).collect::<Vec<_>>();
        json!({
            "effect":effect,
            "model":model,
            "teardown":30000,
            "work":["tool","person"],
            "output":["text-delta","reasoning-delta","image-delta","tool-call-delta","block-end"],
            "accounting":[null,"required","unavailable","required"],
            "owner":"agent-run",
            "emptySystem":"",
            "stopOnFinish":[true,false],
            "parent":"parentSpanId",
            "session":"conversationId",
            "finish":{"registry":["timing","report"],"direct":["timing","timing"]},
            "route":["registry","adapter","transport","adapter"],
            "leases":{
                "detached":["detached","detached","detached",null],
                "previous":[null,"around"],
                "opening":["invalidAround",null,"invalidAround","invalidAround"]
            },
            "inlineSurface":"agent-inline",
            "instructionSource":"agent-system",
            "retainMessages":true,
            "publish":true,
            "terminalOnly":[true,false],
            "ports":{
                "adapter":{"adapter":true,"transport":false},
                "adapterOrTransport":{"adapter":true,"transport":true}
            },
            "failure":{"direct":"receipt","registry":"throw"},
            "errors":{
                "binding":"Missing detached tool continuation binding",
                "stopped":"turn event consumer stopped",
                "noStream":"No model stream is open",
                "closed":"Model stream closed",
                "policy":"Tool policy is complete",
                "continuation":"Tool continuation is complete",
                "detached":"Missing detached tool continuation capability",
                "around":"An around-tool wave is still executing",
                "invalidAround":"Invalid around-tool capability",
                "missingAround":"Missing around-tool capability"
            }
        })
        .to_string()
    })
}
