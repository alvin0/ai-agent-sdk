use super::runtime::{namespaced_policy, sdk_glue};
use super::shapes::{Argument, Capability, Dispatch, Forward, Hooks, Packet, Parameter, ResultShape, Signature, hooks};
use crate::{
    facades::{
        Binding::{Type, Value},
        DefaultValue, Module, applied, link, named,
    },
    render::{Generic, Type as TsType},
};

const SKILLS: &str = "@alvin0/ai-agent-sdk-core/skills";

pub(super) fn bridge(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    link(module, false, &[Value("validateCandidate")], SKILLS);
    link(
        module,
        false,
        &[
            Value("access"),
            Value("open"),
            Value("opendir"),
            Value("realpath"),
            Value("stat"),
        ],
        "node:fs/promises",
    );
    link(module, false, &[Value("homedir")], "node:os");
    link(
        module,
        false,
        &[
            Value("basename"),
            Value("dirname"),
            Value("isAbsolute"),
            Value("join"),
            Value("relative"),
            Value("resolve"),
        ],
        "node:path",
    );
    link(module, false, &[Value("parseDocument")], "yaml");
    link(
        module,
        false,
        &[Type("FileSystemSkillsOptions")],
        "./filesystem-types.ts",
    );
    sdk_glue(module, "skill-filesystem", true, true);
    namespaced_policy(module, "skill-filesystem", "skillFs.");
    capability_table(
        module,
        &[
            "access",
            "open",
            "opendir",
            "realpath",
            "stat",
            "homedir",
            "basename",
            "dirname",
            "isAbsolute",
            "join",
            "relative",
            "resolve",
            "parseDocument",
            "validateCandidate",
            "Buffer",
        ],
    );
    let signature = Signature {
        generic: vec![Generic {
            name: "T",
            constraint: None,
            default: None,
        }],
        params: vec![
            Parameter::required("operation", named("string")),
            Parameter::required("input", named("object")),
            Parameter::required("options", named("FileSystemSkillsOptions")),
            Parameter::optional("signal", named("AbortSignal")),
        ],
        result: applied("Promise", vec![named("T")]),
    };
    forward(module, "run", "skillFilesystem", &[], signature, true);
}

pub(super) fn provider(module: &mut Module) {
    let declarations = "./filesystem-types.ts";
    link(
        module,
        true,
        &[
            Type("FileSystemSkillRoot"),
            Type("FileSystemSkillIoPhase"),
            Type("FileSystemSkillIoEvent"),
            Type("FileSystemSkillsOptions"),
        ],
        declarations,
    );
    link(module, false, &[Type("FileSystemSkillsOptions")], declarations);
    link(
        module,
        false,
        &[Value("nodeGlue"), Value("policy"), Value("run")],
        "./bridge.ts",
    );
    link(
        module,
        false,
        &[
            Value("defineSkill"),
            Value("defineSkillProvider"),
            Type("SkillProvider"),
            Type("SkillProviderListOptions"),
            Type("SkillDefinition"),
        ],
        SKILLS,
    );
    capability_table(
        module,
        &["defineSkill", "defineSkillProvider", "policy", "run", "process"],
    );
    forward(
        module,
        "fileSystemSkills",
        "skillFilesystemProvider",
        &["Create a lazy filesystem provider, refreshed before each agent turn."],
        options(named("FileSystemSkillsOptions"), named("SkillProvider")),
        false,
    );
    forward(
        module,
        "discoverFileSystemSkills",
        "skillFilesystemDiscover",
        &["Eager convenience for CLIs that need definitions rather than a live provider."],
        options(
            TsType::Intersection(vec![
                named("FileSystemSkillsOptions"),
                named("SkillProviderListOptions"),
            ]),
            applied("Promise", vec![TsType::Array(Box::new(named("SkillDefinition")), true)]),
        ),
        true,
    );
}

pub(super) fn plugin(module: &mut Module) {
    link(module, false, &[Value("nodeGlue")], "./bridge.ts");
    link(
        module,
        false,
        &[Value("defineSkillProviderPlugin"), Type("SkillProviderPlugin")],
        SKILLS,
    );
    link(
        module,
        false,
        &[Value("fileSystemSkills"), Type("FileSystemSkillsOptions")],
        "./filesystem-provider.ts",
    );
    capability_table(module, &["fileSystemSkills", "defineSkillProviderPlugin"]);
    forward(
        module,
        "fileSystemSkillProviderPlugin",
        "skillFilesystemPlugin",
        &["Versioned, lazy adapter used by the high-level runtime composition slot."],
        options(named("FileSystemSkillsOptions"), named("SkillProviderPlugin")),
        false,
    );
}

fn options(ty: TsType, result: TsType) -> Signature {
    Signature::new(
        vec![Parameter::defaulted("options", ty, DefaultValue::EmptyObject)],
        result,
    )
}

fn capability_table(module: &mut Module, names: &[&'static str]) {
    let fields = names.iter().map(|name| Capability::Binding(name)).collect::<Vec<_>>();
    hooks(module, "hooks", &fields);
}

fn forward(
    module: &mut Module,
    name: &'static str,
    operation: &'static str,
    comments: crate::facades::Docs,
    signature: Signature,
    asynchronous: bool,
) {
    let args = signature
        .params
        .iter()
        .map(|param| Argument::Binding(param.name))
        .collect();
    Forward {
        name,
        comments,
        signature,
        exported: true,
        asynchronous,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation,
            packet: Packet::Array(args),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}
