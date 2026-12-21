use super::super::{
    Binding::{Type, Value},
    Module, Registry, field, link, named,
};
use super::a2a::{Slot, Surface, hooks};
use crate::render::{Declaration, Item};

pub(in crate::facades) const OUTPUTS: Registry = &[
    ("packages/core/src/agent/tool/json-write-guard.ts", json_write),
    ("packages/mcp/src/client/catalog-policy.ts", catalog_policy),
];

fn json_write(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireAgentRuntime"), Value("agentPolicy")],
        "../../internal/rust-host/agent-policy.ts",
    );
    link(
        module,
        false,
        &[Value("ToolError"), Value("TOOL_ERROR_CODES")],
        "./errors.ts",
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "JsonWriteGuardOptions",
            docs: &["Host policy for tools that write complete workspace file contents."],
            generic: vec![],
            bases: vec![],
            members: vec![field(
                "validateJsonWrites",
                named("boolean"),
                true,
                true,
                &["Validate .json writes with JSON.parse before writing. Defaults to true."],
            )],
        }
    );
    hooks(module, &["agentPolicy", "ToolError", "TOOL_ERROR_CODES"]);
    Surface::new(
        "validateJsonFileContent",
        &[
            ("path", "string"),
            ("content", "string"),
            ("options?", "JsonWriteGuardOptions | null"),
        ],
        "void",
        "jsonWrite",
    )
    .bridge("requireAgentRuntime", "coreJsGlue")
    .operation("c1cPolicy")
    .layout(&[Slot::Action, Slot::Params, Slot::Hooks], None)
    .docs(&[
        "Validate the complete post-write/edit text before any filesystem mutation.",
        "One leading BOM is tolerated; accepted text is never modified or reserialized.",
        "Hosts retain ownership of paths, authorization, size limits and the actual write.",
        "@param path - Host-resolved target file path (including symlink resolution when",
        "supported), used for suffix matching and diagnostics. Terminal separator/dot",
        "segments, Windows trailing dots/spaces and NTFS streams are stripped for suffix",
        "detection on every host OS; authorization remains host-owned.",
        "@param content - Complete proposed file content, including all edits.",
        "@param options - Host opt-out for intentionally incomplete JSON files.",
    ])
    .emit(module);
}

fn catalog_policy(module: &mut Module) {
    link(module, false, &[Type("ToolFilter")], "@alvin0/ai-agent-sdk-core/tools");
    link(
        module,
        false,
        &[Value("requireMcpRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    module.line(r#"// Intern JS string identities so lone UTF-16 units survive the packet.
export function selectRemoteTools<T extends { readonly name: string }>(tools: readonly T[], filter: ToolFilter | undefined): readonly T[] {
  const runtime = requireMcpRuntime()
  const allow = filter?.allow
  const deny = filter?.deny ?? []
  const words = new Uint32Array(2 + (allow?.length ?? 0) + deny.length + tools.length)
  words[0] = allow?.length ?? 0xffffffff
  words[1] = deny.length
  const ids = new Map<string, number>()
  let offset = 2
  function append(name: string) {
    let id = ids.get(name)
    if (id === undefined) {
      id = ids.size + 1
      ids.set(name, id)
    }
    words[offset++] = id
  }
  if (allow !== undefined) for (const name of allow) append(name)
  for (const name of deny) append(name)
  for (const tool of tools) append(tool.name)
  return Array.from(runtime.mcpCatalogPlan(words), index => tools[index]!)
}"#);
}
