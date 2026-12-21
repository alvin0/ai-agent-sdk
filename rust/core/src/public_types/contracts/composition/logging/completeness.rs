//! Core contract schema for `composition/logging/completeness.ts`.

use crate::public_types::contracts::observation::event::ObservationEvent;
use crate::public_types::*;
schema_ref!(data RuntimeObservationHealthSnapshot [RuntimeObservationHealthSnapshot] =>
    "RuntimeObservationHealthSnapshot"
);

record! {
    exported named data ExpectedIntegrationOperation {
        readonly family: String => "family";
        readonly operation: String => "operation";
        readonly logical_operations: f64 => "logicalOperations";
        readonly attempts: f64 => "attempts";
    }
}

literals! {
    internal inline IntegrationCompletenessInputHealthArgument2Value {
        IntegrationEvidence => "integrationEvidence",
    }
}

literals! {
    internal inline IntegrationCompletenessInputSourceValue {
        AuthoritativeExport => "authoritative-export",
        DiagnosticRing => "diagnostic-ring",
    }
}

literals! {
    internal inline IntegrationCompletenessInputCleanupValue {
        Complete => "complete",
        Failed => "failed",
        Unavailable => "unavailable",
    }
}

record! {
    exported named data IntegrationCompletenessInput {
        readonly expected: ReadonlyArray<ExpectedIntegrationOperation> => "expected", "Option::is_none";
        readonly events: ReadonlyArray<Bare<ObservationEvent, symbols::ObservationEvent>> => "events";
        readonly accepted_event_ids: ReadonlyArray<String> => "acceptedEventIds", "Option::is_none";
        readonly health: Pick<RuntimeObservationHealthSnapshot,
            IntegrationCompletenessInputHealthArgument2Value> => "health";
        readonly source: IntegrationCompletenessInputSourceValue => "source";
        readonly diagnostic_evictions: f64 => "diagnosticEvictions", "Option::is_none";
        readonly cleanup: IntegrationCompletenessInputCleanupValue => "cleanup";
    }
}

literals! {
    internal inline IntegrationCompletenessResultStatusValue {
        Complete => "complete",
        Incomplete => "incomplete",
        Unknown => "unknown",
    }
}

literals! {
    internal inline IntegrationCompletenessResultReasonValue {
        Complete => "complete",
        ExpectedInstrumentationUnavailable => "expected-instrumentation-unavailable",
        EvidenceCounterOverflow => "evidence-counter-overflow",
        EvidenceLoss => "evidence-loss",
        DiagnosticRingIncomplete => "diagnostic-ring-incomplete",
        DeliveryAcknowledgmentUnavailable => "delivery-acknowledgment-unavailable",
        DeliveryAcknowledgmentIncomplete => "delivery-acknowledgment-incomplete",
        OperationCardinalityMismatch => "operation-cardinality-mismatch",
        OperationPairingInvalid => "operation-pairing-invalid",
        CleanupFailed => "cleanup-failed",
        CleanupUnavailable => "cleanup-unavailable",
    }
}

record! {
    exported named data IntegrationCompletenessResult {
        readonly status: IntegrationCompletenessResultStatusValue => "status";
        readonly reason: IntegrationCompletenessResultReasonValue => "reason";
    }
}

publish_schema! {
    emit {
        link(type_only [[ObservationEvent]] from "../../observation/index.ts");
        link(type_only [[RuntimeObservationHealthSnapshot]] from "../observation/health.ts");
        section();
        item(ExpectedIntegrationOperation);
        item(IntegrationCompletenessInput);
        item(IntegrationCompletenessResult);
    }
}
