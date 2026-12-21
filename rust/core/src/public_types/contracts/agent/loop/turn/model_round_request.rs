//! Core contract schema for `agent/loop/turn/model-round-request.ts`.

use crate::public_types::contracts::agent::r#loop::turn::types::RunTurnOptions;
use crate::public_types::contracts::contract::generate_options::GenerateOptions;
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

record! {
    internal named host RequestEffects {
        method stopped: JsFn<(), bool> => "stopped";
        method before_step: JsFn<(), Promise<bool>> => "beforeStep";
        method rejected: JsFn<(), Void> => "rejected";
        method project: JsFn<(), Promise<Void>> => "project";
        method checkpoint: JsFn<(), Promise<bool>> => "checkpoint";
        method release_boundary: JsFn<(), Void> => "releaseBoundary";
        method start_round: JsFn<(), Promise<Void>> => "startRound";
        readonly request: GenerateOptions => "request";
    }
}

publish_schema! {
    emit_imports {
        link(type_only [[GenerateOptions]] from "../../../contract/index.ts");
        link(type_only [[Message]] from "../../../message/index.ts");
        link(type_only [[ImageRetentionMetrics]] from "../../history/image-retention.ts");
        link(type_only [[ModelRoundContext], [ModelRoundInput]] from "./model-round-types.ts");
        link(type_only [[RoundResult], [RunTurnOptions]] from "./types.ts");
    }
}

publish_schema! {
    emit_types {
        item(StepDecision);
        item(RequestEffects);
    }
}
