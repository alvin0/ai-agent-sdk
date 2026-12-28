//! Core contract schema for `agent/loop/turn/model-round-request.ts`.

use crate::public_types::contracts::agent::r#loop::turn::types::RunTurnOptions;
use crate::public_types::*;

literals! {
    internal inline StepDecisionValueValueValueValueSourceValueKeyValue {
        Hooks => "hooks",
    }
}

literals! {
    internal inline StepDecisionValueValueValueValueKeyValue {
        BeforeStep => "beforeStep",
    }
}

literals! {
    internal inline StepDecisionArgument2KindValue {
        Reject => "reject",
    }
}

record! {
    internal inline data StepDecisionArgument2Shape {
        readonly kind: StepDecisionArgument2KindValue => "kind";
    }
}

alias! {
    internal StepDecision = Exclude<Awaited<ReturnType<NonNullable<Index<NonNullable<Index<RunTurnOptions,
        StepDecisionValueValueValueValueSourceValueKeyValue>>, StepDecisionValueValueValueValueKeyValue>>>>,
        StepDecisionArgument2Shape>;
}

publish_schema! {
    emit_imports {
        link(type_only [[GenerateOptions]] from "../../../contract/index.ts");
        link(type_only [[Message]] from "../../../message/index.ts");
        link(type_only [[ImageRetentionMetrics]] from "../../history/image-retention.ts");
        link(type_only [[ModelRoundContext]] from "./model-round-types.ts");
        link(type_only [[RunTurnOptions]] from "./types.ts");
    }
}

publish_schema! {
    emit_types {
        item(StepDecision);
    }
}
