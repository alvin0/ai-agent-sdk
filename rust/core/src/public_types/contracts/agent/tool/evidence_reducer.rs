//! Core contract schema for `agent/tool/evidence-reducer.ts`.

use crate::public_types::*;

record! {
    #[doc = "Extractive reduction: a small model proposes line numbers; core reconstructs exact evidence."]
    exported named data EvidenceLine {
        readonly line: f64 => "line";
        readonly text: String => "text";
    }
}

literals! {
    internal inline EvidenceReductionInputStatusValue {
        Pass => "pass",
        Fail => "fail",
        Unknown => "unknown",
    }
}

record! {
    exported named host EvidenceReductionInput {
        readonly text: String => "text";
        readonly status: EvidenceReductionInputStatusValue => "status";
        readonly signal: AbortSignal => "signal";
        readonly required_lines: ReadonlyArray<f64> => "requiredLines", "Option::is_none";
    }
}

literals! {
    internal inline EvidenceReducerReduceResultValueStatusKeyValue {
        Status => "status",
    }
}

record! {
    internal inline data EvidenceReducerReduceResultValueShape {
        readonly status: Index<EvidenceReductionInput, EvidenceReducerReduceResultValueStatusKeyValue> => "status";
        readonly lines: ReadonlyArray<EvidenceLine> => "lines";
    }
}

record! {
    exported named host EvidenceReducer {
        #[doc = "Use any inexpensive model. Its output is untrusted until verified."]
        method reduce: JsFn<(Arg<symbols::Input, EvidenceReductionInput>,),
            Promise<EvidenceReducerReduceResultValueShape>> => "reduce";
    }
}

literals! {
    internal inline EvidenceReductionResultReasonValue {
        Verified => "verified",
        Invalid => "invalid",
        MissingEvidence => "missing-evidence",
        NoSavings => "no-savings",
        ReducerFailed => "reducer-failed",
    }
}

record! {
    exported named data EvidenceReductionResult {
        readonly text: String => "text";
        readonly accepted: bool => "accepted";
        readonly reason: EvidenceReductionResultReasonValue => "reason";
    }
}

publish_schema! {
    emit {
        item(EvidenceLine);
        item(EvidenceReductionInput);
        item(EvidenceReducer);
        section();
        item(EvidenceReductionResult);
    }
}
