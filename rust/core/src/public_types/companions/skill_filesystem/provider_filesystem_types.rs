use super::super::super::*;

record! {
    exported named data FileSystemSkillRoot {
        readonly path: String => "path";
        readonly source: String => "source", "Option::is_none";
    }
}

literals! {
    exported named FileSystemSkillIoPhase {
        Discovery => "discovery",
        Activation => "activation",
        Resource => "resource",
    }
}

literals! {
    internal inline FileSystemSkillIoEventOperation {
        Read => "read",
        Scan => "scan",
    }
}

record! {
    #[doc = "Optional byte-level telemetry for acceptance tests and host diagnostics."]
    exported named data FileSystemSkillIoEvent {
        readonly phase: FileSystemSkillIoPhase => "phase";
        readonly operation: FileSystemSkillIoEventOperation => "operation";
        readonly path: String => "path";
        readonly skill_id: String => "skillId", "Option::is_none";
        readonly bytes_read: f64 => "bytesRead";
        readonly entries_scanned: f64 => "entriesScanned", "Option::is_none";
    }
}

record! {
    exported named host FileSystemSkillsOptions {
        #[doc = "Provider identity used in catalogs and diagnostics. Defaults to filesystem."]
        readonly id: String => "id", "Option::is_none";
        #[doc = "Exact ordered roots. Earlier roots win duplicate ids."]
        readonly roots: ReadonlyArray<Paren<Either<String, FileSystemSkillRoot>>> => "roots", "Option::is_none";
        #[doc = "Base for automatic project discovery. Defaults to lookup cwd, then process.cwd()."]
        readonly cwd: String => "cwd", "Option::is_none";
        #[doc = "Scan `.agents/skills` from cwd through the git root. Defaults to true when roots are omitted."]
        readonly include_project_agents: bool => "includeProjectAgents", "Option::is_none";
        #[doc = "Also scan `.dsh/skills` along the same project chain. Defaults to false."]
        readonly include_project_dsh: bool => "includeProjectDsh", "Option::is_none";
        #[doc = "Add `$HOME/.agents/skills` after project roots. Defaults to false for hermetic SDK usage."]
        readonly include_user_agents: bool => "includeUserAgents", "Option::is_none";
        #[doc = "Hard cap for metadata candidates retained by one provider. Defaults to 1024."]
        readonly max_candidates: f64 => "maxCandidates", "Option::is_none";
        #[doc = "Hard cap for directory entries scanned per discovery root. Defaults to 4,096."]
        readonly max_root_entries: f64 => "maxRootEntries", "Option::is_none";
        #[doc = "Observe bounded filesystem I/O without changing discovery semantics."]
        readonly on_io: JsFn<(Arg<symbols::Event, FileSystemSkillIoEvent>,), Void> => "onIo", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        FileSystemSkillRoot,
        FileSystemSkillIoPhase,
        FileSystemSkillIoEvent,
        FileSystemSkillsOptions,
    ]
}

pub mod symbols {
    symbols! {
        Event => "event",
    }
}
