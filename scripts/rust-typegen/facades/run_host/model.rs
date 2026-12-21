//! Stage overrides and request size probes share an ordered catalog. Size
//! admission must measure exactly the same shape that the adapter receives.
use super::{Module, quote};

enum Tools {
    Inherit,
    Disable,
    DisableIfPresent,
}
enum Prompt {
    Inherit,
    Forced,
}
enum Format {
    Inherit,
    Text,
}
struct Stage {
    key: &'static str,
    tag: Option<&'static str>,
    tools: Tools,
    prompt: Prompt,
    format: Format,
}
const STAGES: &[Stage] = &[
    Stage {
        key: "standard",
        tag: None,
        tools: Tools::Inherit,
        prompt: Prompt::Inherit,
        format: Format::Inherit,
    },
    Stage {
        key: "process",
        tag: Some("process"),
        tools: Tools::Inherit,
        prompt: Prompt::Inherit,
        format: Format::Text,
    },
    Stage {
        key: "finalAnswer",
        tag: Some("final"),
        tools: Tools::DisableIfPresent,
        prompt: Prompt::Inherit,
        format: Format::Inherit,
    },
    Stage {
        key: "forcedFinal",
        tag: Some("forcedFinal"),
        tools: Tools::Disable,
        prompt: Prompt::Forced,
        format: Format::Inherit,
    },
];
const BATCH: usize = 32;
pub(super) fn emit(m: &mut Module) {
    m.import("import type", &["GenerateOptions"], "../../contract/index.ts");
    m.line(&format!("export const modelBatchSize = {BATCH}"));
    let tags = STAGES.iter().filter_map(|s| s.tag.map(quote)).collect::<Vec<_>>();
    m.line(&format!("export type ModelStage = {}", tags.join(" | ")));
    m.line("export function stageInput(input: GenerateOptions, stage?: ModelStage, forcedSystem?: string): GenerateOptions {");
    for row in STAGES {
        let Some(tag) = row.tag else { continue };
        let mut fields = vec!["...input"];
        let mut guard = format!("stage === {}", quote(tag));
        if matches!(row.prompt, Prompt::Forced) {
            fields.push("system: forcedSystem ?? input.system ?? ''");
        }
        if matches!(row.format, Format::Text) {
            fields.push("outputFormat: { type: 'text' }");
        }
        if matches!(row.tools, Tools::DisableIfPresent) {
            guard.push_str(" && input.tools?.length");
        }
        if !matches!(row.tools, Tools::Inherit) {
            fields.push("toolChoice: 'none'");
        }
        m.line(&format!("  if ({guard}) return {{ {} }}", fields.join(", ")));
    }
    m.line("  return input");
    m.line("}");
    m.line("export function stageWidths(bytes: number, size: (stage?: ModelStage) => number) {");
    m.line("  return { bytes,");
    for row in STAGES {
        m.line(&format!(
            "    {}: size({}),",
            row.key,
            row.tag.map(quote).unwrap_or_default()
        ));
    }
    m.line("  }");
    m.line("}");
}
