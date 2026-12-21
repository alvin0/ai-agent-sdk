use crate::companions::sandbox;
use crate::facades::{
    Binding::{Type, Value},
    Module, Parameter, Signature, applied, field, link, named,
};
use crate::render::{Item, Type as TsType, literal};

use super::forward::{Operation, ResultView, constant};

pub(super) mod errors;
pub(super) mod exec;
pub(super) mod modes;
pub(super) mod resources;
pub(super) mod roots;
pub(super) mod runtime;
pub(super) mod surface;

fn array(ty: TsType, readonly: bool) -> TsType {
    TsType::Array(Box::new(ty), readonly)
}

fn emit(
    module: &mut Module,
    name: &'static str,
    comments: crate::render::Docs,
    params: Vec<Parameter>,
    result: TsType,
    view: ResultView,
) {
    Operation {
        entry: "call",
        operation: name,
        name,
        comments,
        signature: Signature::new(params, result),
        view,
    }
    .emit(module);
}

pub(super) fn path(module: &mut Module) {
    link(module, false, &[Value("call")], "./internal/call.ts");
    path_flavor(module);
    emit(
        module,
        "detectFlavor",
        &["Detect the dialect of an absolute path from its own shape."],
        vec![Parameter::required("path", named("string"))],
        named("PathFlavor"),
        ResultView::Plain,
    );
    emit(
        module,
        "isAbsolutePath",
        &["Whether the path is absolute in either dialect."],
        vec![Parameter::required("path", named("string"))],
        named("boolean"),
        ResultView::Plain,
    );
    emit(
        module,
        "normalizePath",
        &[
            "Collapse separators and resolve `.` / `..` lexically, without touching the",
            "filesystem. A `..` that would escape the root is dropped, matching how both",
            "bwrap and Seatbelt treat an over-popped absolute path.",
        ],
        vec![Parameter::required("path", named("string"))],
        named("string"),
        ResultView::Plain,
    );
    emit(
        module,
        "pathSegments",
        &["Normalized segments below the root prefix; the root itself has none."],
        vec![Parameter::required("path", named("string"))],
        array(named("string"), true),
        ResultView::Plain,
    );
    emit(
        module,
        "pathDepth",
        &[
            "Specificity rank used to order overlapping policy entries. A deeper path is",
            "more specific, so it is applied later and wins over a broader ancestor.",
        ],
        vec![Parameter::required("path", named("string"))],
        named("number"),
        ResultView::Plain,
    );
    emit(
        module,
        "samePath",
        &["Whether two paths identify the same location lexically."],
        vec![
            Parameter::required("left", named("string")),
            Parameter::required("right", named("string")),
        ],
        named("boolean"),
        ResultView::Plain,
    );
    emit(
        module,
        "containsPath",
        &[
            "Whether `candidate` is `root` itself or lies beneath it. Comparison is",
            "segment-wise, so `/repo-secrets` is never treated as inside `/repo`.",
        ],
        vec![
            Parameter::required("root", named("string")),
            Parameter::required("candidate", named("string")),
        ],
        named("boolean"),
        ResultView::Plain,
    );
    emit(
        module,
        "joinPath",
        &["Append relative segments to an absolute base, normalizing the result."],
        vec![
            Parameter::required("base", named("string")),
            Parameter::rest("parts", array(named("string"), true)),
        ],
        named("string"),
        ResultView::Plain,
    );
    emit(
        module,
        "parentPath",
        &["The parent of a normalized path, or `undefined` at a filesystem root."],
        vec![Parameter::required("path", named("string"))],
        TsType::Union(vec![named("string"), named("undefined")]),
        ResultView::Optional,
    );
    emit(
        module,
        "ancestorPaths",
        &["Every ancestor of `path` from the filesystem root down to `path` itself."],
        vec![Parameter::required("path", named("string"))],
        array(named("string"), true),
        ResultView::Plain,
    );
    emit(
        module,
        "dedupeRoots",
        &["Drop paths already covered by a broader entry in the same list."],
        vec![Parameter::required("roots", array(named("string"), true))],
        array(named("string"), true),
        ResultView::Frozen,
    );
}

pub(super) fn entries(module: &mut Module) {
    link(module, false, &[Value("call"), Value("freeze")], "./internal/call.ts");
    file_entries(module);
    emit(
        module,
        "orderEntries",
        &[
            "Order entries from broadest to narrowest so a consumer can apply them in",
            "sequence and let the most specific one win. Equal-depth entries keep a stable",
            "lexical order so a policy always produces the same backend profile.",
        ],
        vec![Parameter::required("entries", array(named("FileSystemEntry"), true))],
        array(named("FileSystemEntry"), true),
        ResultView::DeepFrozen,
    );
    emit(
        module,
        "accessFor",
        &[
            "Resolve the effective access for one target against an ordered entry list.",
            "@param target - absolute path being evaluated.",
            "@param entries - carve-outs, in any order.",
            "@param fallback - access to use when no entry covers the target.",
        ],
        vec![
            Parameter::required("target", named("string")),
            Parameter::required("entries", array(named("FileSystemEntry"), true)),
            Parameter::required("fallback", named("FileSystemAccess")),
        ],
        named("FileSystemAccess"),
        ResultView::Plain,
    );
    emit(
        module,
        "entriesWithin",
        &[
            "Entries that carve a narrower rule *inside* `root`. A backend that grants",
            "`root` wholesale must re-apply these afterwards or the grant is too wide.",
        ],
        vec![
            Parameter::required("root", named("string")),
            Parameter::required("entries", array(named("FileSystemEntry"), true)),
        ],
        array(named("FileSystemEntry"), true),
        ResultView::DeepFrozen,
    );
}

pub(super) fn classify(module: &mut Module) {
    link(module, false, &[Value("call"), Value("freeze")], "./internal/call.ts");
    sandbox::classify::emit_0(module);
    emit(
        module,
        "classifyOutcome",
        &[
            "Classify one confined command's outcome.",
            "",
            "Runner failure is tested first, then a seccomp kill (deterministic, no text",
            "matching needed), then the backend's own denial dialect. A cross-backend",
            "union of denial strings is deliberately not used: it would claim denials a",
            "given backend never produces.",
        ],
        vec![
            Parameter::required("outcome", named("CommandOutcome")),
            Parameter::required("input", named("SandboxClassificationInput")),
        ],
        named("SandboxClassification"),
        ResultView::DeepFrozen,
    );
    emit(
        module,
        "annotateStderr",
        &[
            "Append a short, factual note to stderr explaining a sandbox outcome, so a",
            "reader never has to infer confinement from a bare error string.",
        ],
        vec![
            Parameter::required("stderr", named("string")),
            Parameter::required("classification", named("SandboxClassification")),
            Parameter::required("mode", named("string")),
        ],
        named("string"),
        ResultView::Plain,
    );
}

pub(super) fn violation(module: &mut Module) {
    link(module, false, &[Type("SandboxClassification")], "./classify.ts");
    link(module, false, &[Value("call"), Value("freeze")], "./internal/call.ts");
    sandbox::violation::emit_0(module);
    emit(
        module,
        "sandboxViolation",
        &[
            "Build a violation record from a classified outcome.",
            "@returns the record, or `undefined` when the outcome was not a violation.",
        ],
        vec![
            Parameter::required("classification", named("SandboxClassification")),
            Parameter::required("backend", named("SandboxViolationBackend")),
            Parameter::required("mode", named("string")),
        ],
        TsType::Union(vec![named("SandboxViolation"), named("undefined")]),
        ResultView::OptionalDeepFrozen,
    );
}

fn path_flavor(module: &mut Module) {
    struct PathFlavor;
    impl crate::render::Declaration for PathFlavor {
        fn declaration() -> Item {
            Item::Alias {
                exported: true,
                name: "PathFlavor",
                docs: &["Which lexical dialect a path is written in."],
                generic: vec![],
                ty: TsType::Union(vec![literal("posix"), literal("win32")]),
            }
        }
    }
    module.item::<PathFlavor>();
}

fn file_entries(module: &mut Module) {
    struct Access;
    impl crate::render::Declaration for Access {
        fn declaration() -> Item {
            Item::Alias {
                exported: true,
                name: "FileSystemAccess",
                docs: &["What one entry grants for the subtree it names."],
                generic: vec![],
                ty: TsType::Union(vec![literal("write"), literal("read"), literal("deny")]),
            }
        }
    }
    struct Entry;
    impl crate::render::Declaration for Entry {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "FileSystemEntry",
                docs: &["One carve-out in a filesystem policy."],
                generic: vec![],
                bases: vec![],
                members: vec![
                    field(
                        "path",
                        named("string"),
                        true,
                        false,
                        &["Absolute path whose subtree this entry governs."],
                    ),
                    field(
                        "access",
                        named("FileSystemAccess"),
                        true,
                        false,
                        &["Access granted for that subtree, overriding any broader entry."],
                    ),
                ],
            }
        }
    }
    module.item::<Access>();
    module.item::<Entry>();
}

pub(super) fn exec_types(module: &mut Module) {
    link(module, false, &[Value("call"), Value("freeze")], "./internal/call.ts");
    sandbox::exec_types::emit_0(module);
    constant(
        module,
        "call",
        "DEFAULT_EXEC_OUTCOMES",
        "defaultExecOutcomes",
        &["The outcome each capability maps to, before a deployment adjusts it."],
        applied(
            "Readonly",
            vec![applied("Record", vec![named("ExecCapability"), named("ExecOutcome")])],
        ),
        ResultView::DeepFrozen,
    );
}
