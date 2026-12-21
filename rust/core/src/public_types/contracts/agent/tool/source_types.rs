//! Core contract schema for `agent/tool/source-types.ts`.

use crate::public_types::contracts::agent::tool::definition::ToolDefinition;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::*;

record! {
    exported named host ToolCatalogSnapshot {
        readonly revision: String => "revision";
        readonly tools: ReadonlyArray<Bare<ToolDefinition, symbols::ToolDefinition>> => "tools";
    }
}

record! {
    exported named host ToolSourceSnapshotOptions {
        readonly signal: AbortSignal => "signal";
        readonly logger: SdkLogger => "logger";
    }
}

literals! {
    internal inline ToolSourceKindValue {
        ToolSource => "tool-source",
    }
}

record! {
    exported named host ToolSource {
        readonly kind: ToolSourceKindValue => "kind";
        readonly api_version: Int<1> => "apiVersion";
        readonly id: String => "id";
        readonly snapshot: JsFn<(Arg<symbols::Options, ToolSourceSnapshotOptions>,), ToolCatalogSnapshot> => "snapshot";
    }
}

literals! {
    internal inline ToolSourceDefinitionArgument2Value {
        Kind => "kind",
        ApiVersion => "apiVersion",
    }
}

alias! {
    exported ToolSourceDefinition = Omit<ToolSource, ToolSourceDefinitionArgument2Value>;
}

record! {
    exported named host CapturedToolSource extends [ToolSource] flatten [base: ToolSource] {
    }
}

record! {
    exported named data ToolSourceRunReference {
        readonly source_id: String => "sourceId";
        readonly revision: String => "revision";
    }
}

record! {
    exported named host ToolSourceRunSnapshot {
        readonly tools: ReadonlyArray<Bare<ToolDefinition, symbols::ToolDefinition>> => "tools";
        readonly references: ReadonlyArray<ToolSourceRunReference> => "references";
    }
}

publish_schema! {
    emit {
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        link(type_only [[ToolDefinition]] from "./definition.ts");
        item(ToolCatalogSnapshot);
        item(ToolSourceSnapshotOptions);
        item(ToolSource);
        item(ToolSourceDefinition);
        item(CapturedToolSource);
        item(ToolSourceRunReference);
        item(ToolSourceRunSnapshot);
    }
}
