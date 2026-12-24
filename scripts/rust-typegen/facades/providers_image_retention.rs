//! Session image retention host: limits from the Rust constant file, identity-keyed registries
//! the Rust option resolver fills, and request projections run by the Rust history image host.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Slot, Surface, surfaces};
use super::codex_surface::comment;

#[path = "../../../rust/core/src/history/image_constants.rs"]
mod constants;

fn options(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireRustRuntime", "coreJsGlue")
        .operation("imageRetention")
        .layout(&[Slot::Action, Slot::Raw("registries"), Slot::Params], None)
}

fn images(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("", "historyImages")
        .operation(action)
        .layout(&[Slot::Params], None)
        .flat()
}

/// The public types of `agent/history/image-retention.ts`, stated ahead of the runtime forwarding.
fn public_types(module: &mut Module) {
    let mut schema = Module::default();
    crate::contracts::agent::history::image_retention::emit(&mut schema);
    module.counts.escapes += schema.counts.escapes;
    module.counts.members += schema.counts.members;
    for line in schema
        .finish()
        .lines()
        .filter(|line| *line != "// @generated section boundary")
    {
        module.line(line);
    }
}

pub(super) fn host(module: &mut Module) {
    link(module, false, &[Type("Message")], "../../message/index.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Value("historyImages")],
        "../../internal/rust-host/history-images.ts",
    );
    module.line(&format!(
        "export const MAX_IMAGE_RETENTION_KEEP_LATEST = {}",
        constants::MAX_IMAGE_RETENTION_KEEP_LATEST
    ));
    module.line(&format!(
        "export const MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS = {}",
        constants::MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS
    ));
    module.line(&format!(
        "export const DEFAULT_IMAGE_RETENTION_PLACEHOLDER = '{}'",
        constants::DEFAULT_IMAGE_RETENTION_PLACEHOLDER
    ));
    public_types(module);
    comment(
        module,
        &["Placeholder projections per resolved policy, shared by request and persisted pruning."],
        0,
    );
    module.line(
        "export const imageProjectionCaches = new WeakMap<ResolvedImageRetentionOptions, WeakMap<object, unknown>>()",
    );
    module.line("const registries = {");
    module.line("  resolved: new WeakMap<object, ResolvedImageRetentionOptions>(),");
    module.line("  runs: new WeakMap<object, ResolvedImageRetentionOptions | undefined>(),");
    module.line("}");
    module.line("export function imagePlaceholderHandle() {");
    module
        .line("  return (registries as { defaultPlaceholder?: ImageRetentionPlaceholderFactory }).defaultPlaceholder");
    module.line("}");
    let input = ("input", "ImageRetentionOptions | undefined");
    let resolved = "ResolvedImageRetentionOptions | undefined";
    let projection = "{ readonly messages: readonly Message[]; readonly metrics: ImageRetentionMetrics; \
                      readonly serializedBytesDelta: number }";
    surfaces(
        module,
        vec![
            options("resolveImageRetention", &[input], resolved, "resolve"),
            options(
                "captureRunImageRetention",
                &[("runOptions", "object"), input],
                "void",
                "capture",
            )
            .docs(&["Bind one captured retention policy to a model run so rounds reuse its resolution."]),
            options(
                "imageRetentionForRun",
                &[
                    ("runOptions", "object"),
                    ("fallback", "ImageRetentionOptions | undefined"),
                ],
                resolved,
                "forRun",
            )
            .docs(&["Resolve only for unsnapshotted internal callers; normal runs use the captured entry."]),
            images("countImages", &[("value", "unknown")], "number", "count"),
            images(
                "retainLatestImagesInMessages",
                &[
                    ("messages", "readonly Message[]"),
                    ("policy", "ResolvedImageRetentionOptions"),
                ],
                projection,
                "messages",
            ),
        ],
    );
}
