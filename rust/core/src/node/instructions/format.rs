//! Pure formatting of instruction files. The Node wire and Rust applications use the same plan.
use super::{text, trim};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

/// An instruction file read by the application. Content is trimmed only for comparison and rendering.
#[derive(Clone, Debug)]
pub struct LoadedInstructionFile {
    /// Absolute path used for deduplication.
    pub absolute_path: String,
    /// Project-relative name used in the prompt.
    pub display_path: String,
    /// Original instruction text.
    pub content: String,
    /// Modification time in milliseconds since the Unix epoch.
    pub mtime_ms: f64,
    /// Size of the file in bytes, before decoding.
    pub size: u64,
}

/// Rendered section and file membership in input order.
pub struct RenderedInstructions<'a> {
    /// Text including the introduction and any notice that fits.
    pub text: String,
    /// Content fingerprint used by the context section.
    pub revision: String,
    /// Files fitting the byte budget.
    pub included: Vec<&'a LoadedInstructionFile>,
    /// Files skipped because they would exceed the budget.
    pub omitted: Vec<&'a LoadedInstructionFile>,
}

pub(super) trait File {
    fn path(&self) -> &str;
    fn display(&self) -> &str;
    fn content(&self) -> &str;
}

impl File for Value {
    fn path(&self) -> &str {
        text(self, "absolutePath")
    }
    fn display(&self) -> &str {
        text(self, "displayPath")
    }
    fn content(&self) -> &str {
        text(self, "content")
    }
}

impl File for LoadedInstructionFile {
    fn path(&self) -> &str {
        &self.absolute_path
    }
    fn display(&self) -> &str {
        &self.display_path
    }
    fn content(&self) -> &str {
        &self.content
    }
}

pub(super) fn dedupe(files: &[impl File]) -> Vec<usize> {
    let (mut paths, mut contents) = (HashSet::new(), HashSet::new());
    files
        .iter()
        .enumerate()
        .filter_map(|(index, file)| {
            (paths.insert(file.path()) && contents.insert(trim(file.content()))).then_some(index)
        })
        .collect()
}

/// Keep the first occurrence of each path and trimmed body, in discovery order.
pub fn dedupe_by_content(files: &[LoadedInstructionFile]) -> Vec<LoadedInstructionFile> {
    dedupe(files)
        .into_iter()
        .filter_map(|i| files.get(i).cloned())
        .collect()
}

#[derive(Serialize)]
pub(super) struct Plan {
    text: String,
    revision: String,
    included: Vec<usize>,
    omitted: Vec<usize>,
}

fn notice(output: &mut String, paths: &[&str], limit: usize) {
    if paths.is_empty() {
        return;
    }
    let remaining = limit.saturating_sub(output.len());
    let detail = format!(
        "\n\nOmitted for the {limit}-byte instruction budget: {}.",
        paths.join(", ")
    );
    if detail.len() <= remaining {
        output.push_str(&detail);
        return;
    }
    let count = paths.len();
    let noun = if count == 1 { "file" } else { "files" };
    let brief = format!("\n\nOmitted {count} instruction {noun}.");
    if brief.len() <= remaining {
        output.push_str(&brief);
    }
}

pub(super) fn plan(files: &[impl File], intro: &str, limit: u64) -> Option<Plan> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let mut output = intro.to_owned();
    let mut included = Vec::new();
    let mut omitted = Vec::new();
    let mut paths = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let block = format!("\n\nInstructions from: {}\n\n{}", file.display(), trim(file.content()));
        if output.len().saturating_add(block.len()) > limit {
            paths.push(file.display());
            omitted.push(index);
        } else {
            output.push_str(&block);
            included.push(index);
        }
    }
    if included.is_empty() {
        return None;
    }
    notice(&mut output, &paths, limit);
    Some(Plan {
        revision: format!("{:x}", Sha256::digest(output.as_bytes())),
        text: output,
        included,
        omitted,
    })
}

/// Render a file list under a UTF-8 byte budget. Returns None when no block fits.
/// Call dedupe_by_content first to remove duplicate bodies.
pub fn render_instructions<'a>(
    files: &'a [LoadedInstructionFile],
    intro: &str,
    max_bytes: u64,
) -> Option<RenderedInstructions<'a>> {
    let plan = plan(files, intro, max_bytes)?;
    let select = |rows: Vec<usize>| rows.into_iter().filter_map(|i| files.get(i)).collect();
    Some(RenderedInstructions {
        text: plan.text,
        revision: plan.revision,
        included: select(plan.included),
        omitted: select(plan.omitted),
    })
}
