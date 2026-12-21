use crate::render::{Declaration, Item};

use super::super::{DefaultValue, Docs, Module, Parameter, Type, applied, field, named};
use super::delegate_shape::{Delegate, DelegatedClass, Factory};

struct Options;

impl Declaration for Options {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "SkillCatalogOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "allowedSkillIds",
                    readonly_array("string"),
                    true,
                    true,
                    &["When present, only these skill ids are visible or loadable."],
                ),
                field("maxSkills", named("number"), true, true, &[]),
                field("maxCatalogBytes", named("number"), true, true, &[]),
                field(
                    "strictCandidates",
                    named("boolean"),
                    true,
                    true,
                    &["Invalid provider candidates are skipped by default; strict mode rejects the discovery."],
                ),
                field(
                    "onDiagnostic",
                    named("SkillDiagnosticObserver"),
                    true,
                    true,
                    &["Receives bounded diagnostics for invalid or excluded provider candidates."],
                ),
            ],
        }
    }
}

fn readonly_array(element: &'static str) -> Type {
    Type::Array(Box::new(named(element)), true)
}

fn optional(ty: Type) -> Type {
    Type::Union(vec![ty, named("undefined")])
}

fn promise(ty: Type) -> Type {
    applied("Promise", vec![ty])
}

fn method(params: Vec<Parameter>, result: Type, comments: Docs) -> Delegate {
    let returns = !matches!(result, Type::Name("void"));
    Delegate::Method {
        params,
        result: Some(result),
        returns,
        comments,
        trailing_default: None,
    }
}

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [[createSkillCatalogHost]] from "../../internal/rust-host/skill-catalog.ts");
    ts_link!(module, type_only [
        [SkillDefinition], [SkillLookupOptions], [SkillResourceSummary], [SkillSummary]
    ] from "./definition.ts");
    ts_link!(module, type_only [[SkillDiagnosticObserver]] from "./catalog-diagnostics.ts");
    ts_link!(module, type_only [[ActivatedSkillSnapshot], [RuntimeSkillSource]] from "./provider/types.ts");
    module.item::<Options>();
    let id = || Parameter::required("id", named("string"));
    let value = || Parameter::required("value", named("unknown"));
    let options = || Parameter::defaulted("options", named("SkillLookupOptions"), DefaultValue::EmptyObject);
    let definition = || promise(optional(named("SkillDefinition")));
    DelegatedClass {
        name: "SkillCatalog",
        type_parameter: None,
        implements: None,
        comments: &[],
        fields: vec![],
        binding: "host",
        binding_type: named("SkillCatalog"),
        factory: Factory::FunctionWithOwner("createSkillCatalogHost"),
        initializer: vec![
            Parameter::required("sources", readonly_array("RuntimeSkillSource")),
            Parameter::defaulted("options", named("SkillCatalogOptions"), DefaultValue::EmptyObject),
        ],
        restore: None,
        delegates: vec![
            (
                "discover",
                method(
                    vec![options()],
                    promise(readonly_array("SkillSummary")),
                    &["Refresh provider metadata. Direct definitions remain available without I/O."],
                ),
            ),
            (
                "summaries",
                method(
                    vec![],
                    readonly_array("SkillSummary"),
                    &["Last successfully discovered catalog. Direct skills are present immediately."],
                ),
            ),
            (
                "load",
                method(
                    vec![id(), options()],
                    definition(),
                    &["Load a complete body on demand. Provider definitions are intentionally not cached."],
                ),
            ),
            (
                "activate",
                method(
                    vec![id(), options()],
                    definition(),
                    &["Load one selected skill and remember its small resource manifest."],
                ),
            ),
            ("isActivated", method(vec![id()], named("boolean"), &[])),
            (
                "activatedResources",
                method(vec![id()], optional(readonly_array("SkillResourceSummary")), &[]),
            ),
            (
                "activatedSummaries",
                method(vec![], readonly_array("SkillSummary"), &[]),
            ),
            (
                "activatedSkillReferences",
                method(vec![], readonly_array("ActivatedSkillSnapshot"), &[]),
            ),
            ("clearActivations", method(vec![], named("void"), &[])),
            (
                "validateReferenceOwner",
                method(vec![value()], named("ActivatedSkillSnapshot"), &[]),
            ),
            (
                "restoreReference",
                method(vec![value(), options()], promise(named("SkillDefinition")), &[]),
            ),
            (
                "readResource",
                method(
                    vec![id(), Parameter::required("path", named("string")), options()],
                    promise(optional(named("string"))),
                    &["Read one advertised resource without hydrating the rest of the bundle."],
                ),
            ),
        ],
    }
    .emit(module);
}
