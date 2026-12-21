//! Core contract schema for `logging/types.ts`.

use crate::public_types::*;
projected_ref!(JsonObject => "JsonObject" = Obj);

literals! {
    exported named LogLevel {
        Trace => "trace",
        Debug => "debug",
        Info => "info",
        Warn => "warn",
        Error => "error",
        Fatal => "fatal",
    }
}

record! {
    #[doc = "Minimal structured logger contract shared without reversing observation ownership."]
    exported named host SdkLogger {
        method child: JsFn<(Arg<symbols::Fields, Readonly<JsonObject>>,), SdkLogger> => "child";
        method trace: JsFn<(Arg<symbols::Message2, String>, OptArg<symbols::Fields, Readonly<JsonObject>>,),
            Void> => "trace";
        method debug: JsFn<(Arg<symbols::Message2, String>, OptArg<symbols::Fields, Readonly<JsonObject>>,),
            Void> => "debug";
        method info: JsFn<(Arg<symbols::Message2, String>, OptArg<symbols::Fields, Readonly<JsonObject>>,),
            Void> => "info";
        method warn: JsFn<(Arg<symbols::Message2, String>, OptArg<symbols::Fields, Readonly<JsonObject>>,),
            Void> => "warn";
        method error: JsFn<(Arg<symbols::Message2, String>, OptArg<symbols::Fields, Readonly<JsonObject>>,),
            Void> => "error";
        method fatal: JsFn<(Arg<symbols::Message2, String>, OptArg<symbols::Fields, Readonly<JsonObject>>,),
            Void> => "fatal";
    }
}

literals! {
    internal named LoggedOperationStatus {
        Success => "success",
        Error => "error",
        Aborted => "aborted",
        Rejected => "rejected",
        Unknown => "unknown",
    }
}

literals! {
    internal inline IntegrationOperationEvidenceFieldsBranch1Part2KindValue {
        LogicalStart => "logical-start",
    }
}

record! {
    internal inline data IntegrationOperationEvidenceFieldsBranch1Part2Shape {
        readonly integration_schema_version: Int<1> => "integrationSchemaVersion";
        readonly integration_family: String => "integrationFamily";
        readonly integration_operation: String => "integrationOperation";
        readonly operation_id: String => "operationId";
        readonly kind: IntegrationOperationEvidenceFieldsBranch1Part2KindValue => "kind";
    }
}

literals! {
    internal inline IntegrationOperationEvidenceFieldsBranch2Part2KindValue {
        AttemptStart => "attempt-start",
    }
}

record! {
    internal inline data IntegrationOperationEvidenceFieldsBranch2Part2Shape {
        readonly integration_schema_version: Int<1> => "integrationSchemaVersion";
        readonly integration_family: String => "integrationFamily";
        readonly integration_operation: String => "integrationOperation";
        readonly operation_id: String => "operationId";
        readonly kind: IntegrationOperationEvidenceFieldsBranch2Part2KindValue => "kind";
        readonly attempt_id: String => "attemptId";
        readonly attempt_number: f64 => "attemptNumber";
    }
}

literals! {
    internal inline IntegrationOperationEvidenceFieldsBranch3Part2KindValue {
        AttemptTerminal => "attempt-terminal",
    }
}

record! {
    internal inline data IntegrationOperationEvidenceFieldsBranch3Part2Shape {
        readonly integration_schema_version: Int<1> => "integrationSchemaVersion";
        readonly integration_family: String => "integrationFamily";
        readonly integration_operation: String => "integrationOperation";
        readonly operation_id: String => "operationId";
        readonly kind: IntegrationOperationEvidenceFieldsBranch3Part2KindValue => "kind";
        readonly attempt_id: String => "attemptId";
        readonly attempt_number: f64 => "attemptNumber";
        readonly status: LoggedOperationStatus => "status";
        readonly duration_ms: f64 => "durationMs";
        readonly error_code: String => "errorCode", "Option::is_none";
    }
}

literals! {
    internal inline IntegrationOperationEvidenceFieldsBranch4Part2KindValue {
        LogicalTerminal => "logical-terminal",
    }
}

record! {
    internal inline data IntegrationOperationEvidenceFieldsBranch4Part2Shape {
        readonly integration_schema_version: Int<1> => "integrationSchemaVersion";
        readonly integration_family: String => "integrationFamily";
        readonly integration_operation: String => "integrationOperation";
        readonly operation_id: String => "operationId";
        readonly kind: IntegrationOperationEvidenceFieldsBranch4Part2KindValue => "kind";
        readonly status: LoggedOperationStatus => "status";
        readonly duration_ms: f64 => "durationMs";
        readonly error_code: String => "errorCode", "Option::is_none";
    }
}

union! {
    #[doc = "Metadata-only operation envelope shared by runtime-active integrations."]
    exported named data IntegrationOperationEvidenceFields {
        Branch1(Box<Group<And<JsonObject, IntegrationOperationEvidenceFieldsBranch1Part2Shape>>>),
        Branch2(Box<Group<And<JsonObject, IntegrationOperationEvidenceFieldsBranch2Part2Shape>>>),
        Branch3(Box<Group<And<JsonObject, IntegrationOperationEvidenceFieldsBranch3Part2Shape>>>),
        Branch4(Box<Group<And<JsonObject, IntegrationOperationEvidenceFieldsBranch4Part2Shape>>>),
    }
}

publish_schema! {
    emit {
        link(type_only [[JsonObject]] from "../primitives/json.ts");
        item(LogLevel);
        item(SdkLogger);
        item(LoggedOperationStatus);
        item(IntegrationOperationEvidenceFields);
    }
}
