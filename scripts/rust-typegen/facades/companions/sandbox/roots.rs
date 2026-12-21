use crate::companions::sandbox;
use crate::facades::companions::forward::{Initializer, Operation, ResultView, constant};
use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Module, Parameter, Signature, link, named,
};

use super::{array, emit as forward};

pub(in crate::facades::companions) fn emit(module: &mut Module) {
    link(
        module,
        false,
        &[Type("FileSystemAccess"), Type("FileSystemEntry")],
        "./entries.ts",
    );
    link(module, false, &[Value("call"), Value("freeze")], "./internal/call.ts");
    link(module, false, &[Type("SandboxPolicy")], "./policy.ts");
    root_types(module);
    forward(
        module,
        "grantLayers",
        &[
            "Resolve a policy into the ordered layers that express it.",
            "",
            "Layers are sorted broadest to narrowest, and an explicit entry wins a tie at",
            "equal depth so a deployment can deliberately reopen a protected subpath. A",
            "layer that would not change the access already in force is dropped, so the",
            "result carries no mount or profile rule that does nothing.",
        ],
        vec![
            Parameter::required("policy", named("SandboxPolicy")),
            Parameter::defaulted("options", named("WritableRootOptions"), DefaultValue::EmptyObject),
        ],
        array(named("GrantLayer"), true),
        ResultView::DeepFrozen,
    );
    Operation {
        entry: "call",
        name: "accessInLayers",
        operation: "accessInLayers",
        comments: &[
            "The access in force at one path, given layers already applied in order.",
            "The last layer whose subtree contains the path wins, which is what makes a",
            "narrower grant reopen a denied parent.",
        ],
        signature: Signature::new(
            vec![
                Parameter::required("target", named("string")),
                Parameter::required("layers", array(named("GrantLayer"), true)),
                Parameter::required("baseline", named("FileSystemAccess")),
            ],
            named("FileSystemAccess"),
        ),
        view: ResultView::Plain,
    }
    .emit_with_default(module, Some(Initializer::Binding("BASELINE_ACCESS")));
    sandbox::roots::emit_2(module);
    forward(
        module,
        "writableRoots",
        &[
            "The writable subtrees and their re-denials, flattened from {@link grantLayers}",
            "for callers that only need the two lists. Order is preserved; a narrower grant",
            "beneath a denial appears in `roots` after the denial it reopens.",
        ],
        vec![
            Parameter::required("policy", named("SandboxPolicy")),
            Parameter::defaulted("options", named("WritableRootOptions"), DefaultValue::EmptyObject),
        ],
        named("WritableRootSet"),
        ResultView::DeepFrozen,
    );
    forward(
        module,
        "unreadablePaths",
        &["Subtrees whose contents must not be readable, for backends that can mask."],
        vec![
            Parameter::required("policy", named("SandboxPolicy")),
            Parameter::defaulted("options", named("WritableRootOptions"), DefaultValue::EmptyObject),
        ],
        array(named("string"), true),
        ResultView::DeepFrozen,
    );
    sandbox::roots::emit_3(module);
}

fn root_types(module: &mut Module) {
    constant(
        module,
        "call",
        "PROTECTED_SUBPATHS",
        "protectedSubpaths",
        &[
            "Directory names never writable inside a granted root. Writing `.git` lets a",
            "command install a hook that runs arbitrary code on the next git invocation,",
            "which defeats the point of confining the command; the credential files are",
            "there so a confined command cannot rewrite the caller's own authentication.",
            "They stay readable — this is a write boundary, not a read boundary.",
        ],
        array(named("string"), true),
        ResultView::DeepFrozen,
    );
    sandbox::roots::emit_0(module);
    constant(
        module,
        "call",
        "BASELINE_ACCESS",
        "baseline",
        &[
            "The baseline every policy starts from: the host is readable and nothing is",
            "writable. Layers only ever move a subtree away from this.",
        ],
        named("FileSystemAccess"),
        ResultView::Plain,
    );
    sandbox::roots::emit_1(module);
}
