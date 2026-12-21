use super::super::super::*;

record! {
    #[doc = "One tool call the loop committed, as seen by the path extractor."]
    exported named data InstructionToolTouch {
        readonly tool_name: String => "toolName";
        readonly raw_arguments: String => "rawArguments";
        readonly failed: bool => "failed";
    }
}

literals! {
    internal inline ProjectInstructionsOptionsPerDirectory {
        First => "first",
        All => "all",
    }
}

record! {
    exported named host ProjectInstructionsOptions {
        #[doc = "Section id on the model surface. Defaults to `project-instructions`."]
        readonly id: String => "id", "Option::is_none";
        #[doc = "Session working directory. Defaults to `process.cwd()`."]
        readonly cwd: String => "cwd", "Option::is_none";
        #[doc = "One absolute file read before any project file — the user's own standing"]
        #[doc = "instructions. No default: a package does not guess where a host keeps them."]
        readonly global_file: String => "globalFile", "Option::is_none";
        #[doc = "Directory entries that stop the upward walk. Defaults to `['.git']`."]
        readonly project_root_markers: ReadonlyArray<String> => "projectRootMarkers", "Option::is_none";
        #[doc = "Same-directory candidates in precedence order. Defaults to override-then-`AGENTS.md`."]
        readonly file_names: ReadonlyArray<String> => "fileNames", "Option::is_none";
        #[doc = "`first` loads the first candidate present in a directory (Codex semantics);"]
        #[doc = "`all` loads every present candidate (deepseek-harness semantics)."]
        #[doc = "Defaults to `first`."]
        readonly per_directory: ProjectInstructionsOptionsPerDirectory => "perDirectory", "Option::is_none";
        #[doc = "Total UTF-8 ceiling for the rendered section. Defaults to 64 KiB."]
        readonly max_bytes: f64 => "maxBytes", "Option::is_none";
        #[doc = "Per-file UTF-8 ceiling. Defaults to {@link ProjectInstructionsOptions.maxBytes}."]
        readonly max_file_bytes: f64 => "maxFileBytes", "Option::is_none";
        #[doc = "Also scan directories below `cwd` once a tool touches a file inside them."]
        #[doc = ""]
        #[doc = "A model that opens `packages/api/handler.ts` gets `packages/api/AGENTS.md`"]
        #[doc = "without the host having predicted the path. Defaults to true."]
        readonly nested: bool => "nested", "Option::is_none";
        #[doc = "Which committed tool call touched which path."]
        #[doc = ""]
        #[doc = "Defaults to reading a `file_path` or `path` string from JSON arguments of a"]
        #[doc = "call that succeeded. Replace it when your tools name the argument otherwise."]
        readonly file_path_from_touch:
            JsFn<
                (Arg<symbols::Touch, InstructionToolTouch>,),
                Either<String, Undefined>,
            > => "filePathFromTouch", "Option::is_none";
        #[doc = "Most descendant directories kept in scope at once. Defaults to 256."]
        #[doc = ""]
        #[doc = "Each retained directory is re-probed before every model round, so this"]
        #[doc = "bounds the per-step filesystem cost of an agent that walks a large tree."]
        readonly max_nested_dirs: f64 => "maxNestedDirs", "Option::is_none";
        #[doc = "Called once per conversation when {@link ProjectInstructionsOptions.maxNestedDirs} is reached."]
        readonly on_nested_limit: JsFn<(Arg<symbols::Limit, f64>,), Void> => "onNestedLimit", "Option::is_none";
        #[doc = "Conversations whose accumulated subtrees this section instance remembers."]
        #[doc = ""]
        #[doc = "One section object is normally mounted on a definition that many sessions"]
        #[doc = "instantiate, so its per-conversation state is kept in a bounded map and the"]
        #[doc = "least recently used conversation is dropped first. Defaults to 64."]
        readonly max_tracked_scopes: f64 => "maxTrackedScopes", "Option::is_none";
        #[doc = "Leading paragraph placed above the files. A default is supplied."]
        readonly intro: String => "intro", "Option::is_none";
        #[doc = "Replaces the live node when every instruction file disappears."]
        readonly retraction_text: String => "retractionText", "Option::is_none";
    }
}

literals! {
    internal inline ResolvedInstructionsConfigPerDirectory {
        First => "first",
        All => "all",
    }
}

record! {
    exported named host ResolvedInstructionsConfig {
        readonly id: String => "id";
        readonly cwd: String => "cwd";
        readonly global_file: Either<String, Undefined> => "globalFile";
        readonly project_root_markers: ReadonlyArray<String> => "projectRootMarkers";
        readonly file_names: ReadonlyArray<String> => "fileNames";
        readonly per_directory: ResolvedInstructionsConfigPerDirectory => "perDirectory";
        readonly max_bytes: f64 => "maxBytes";
        readonly max_file_bytes: f64 => "maxFileBytes";
        readonly nested: bool => "nested";
        readonly max_nested_dirs: f64 => "maxNestedDirs";
        readonly on_nested_limit: Either<Paren<JsFn<(Arg<symbols::Limit, f64>,), Void>>, Undefined> => "onNestedLimit";
        readonly max_tracked_scopes: f64 => "maxTrackedScopes";
        readonly file_path_from_touch:
            JsFn<(Arg<symbols::Touch, InstructionToolTouch>,), Either<String, Undefined>> => "filePathFromTouch";
        readonly intro: String => "intro";
        readonly retraction_text: String => "retractionText";
    }
}

publish! {
    emit_0
    imports []
    items [
        InstructionToolTouch,
        ProjectInstructionsOptions,
        ResolvedInstructionsConfig,
    ]
}

pub mod symbols {
    symbols! {
        Limit => "limit",
        Touch => "touch",
    }
}
