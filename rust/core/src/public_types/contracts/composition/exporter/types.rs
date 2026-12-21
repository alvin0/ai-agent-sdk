//! Core contract schema for `composition/exporter/types.ts`.

use crate::public_types::contracts::agent::accounting::delivery_types::ObservationDeliveryAck;
use crate::public_types::contracts::agent::accounting::delivery_types::ObservationDeliveryBatch;
use crate::public_types::contracts::agent::accounting::delivery_types::ObservationExportItem;
use crate::public_types::contracts::observation::port::ObservationBoundary;
use crate::public_types::*;

literals! {
    internal inline ObservationExporterPluginKindValue {
        ObservationExporter => "observation-exporter",
    }
}

query!(TypeOfOBSERVATIONEXPORTERAPIVERSION = Int<1> => "OBSERVATION_EXPORTER_API_VERSION");

union! {
    internal inline host ObservationExporterPluginStageResultUnion {
        Void(Void),
        Promise(Promise<Void>),
    }
}

record! {
    #[doc = "Distinct from the preserved marker-free advanced-bus ObservationExporter."]
    exported named host ObservationExporterPlugin {
        readonly kind: ObservationExporterPluginKindValue => "kind";
        readonly api_version: TypeOfOBSERVATIONEXPORTERAPIVERSION => "apiVersion";
        readonly id: String => "id";
        readonly supported_boundaries: ReadonlyArray<ObservationBoundary> => "supportedBoundaries";
        readonly ready: JsFn<(Arg<symbols::Signal, AbortSignal>,), Promise<Void>> => "ready", "Option::is_none";
        readonly stage: JsFn<(Arg<symbols::Item, ObservationExportItem>,),
            ObservationExporterPluginStageResultUnion> => "stage", "Option::is_none";
        readonly export: JsFn<(Arg<symbols::Batch, ObservationDeliveryBatch>, Arg<symbols::Signal,
            AbortSignal>,), Promise<ObservationDeliveryAck>> => "export";
        readonly shutdown: JsFn<(Arg<symbols::Signal, AbortSignal>,), Promise<Void>> => "shutdown", "Option::is_none";
    }
}

literals! {
    internal inline ObservationExporterPluginDefinitionArgument2Value {
        Kind => "kind",
        ApiVersion => "apiVersion",
    }
}

alias! {
    exported ObservationExporterPluginDefinition = Omit<ObservationExporterPlugin,
        ObservationExporterPluginDefinitionArgument2Value>;
}

literals! {
    internal inline RuntimeObservationExporterRegistrationOwnershipValue {
        Borrowed => "borrowed",
        Owned => "owned",
    }
}

literals! {
    internal inline RuntimeObservationExporterRegistrationRequirementValue {
        Required => "required",
        BestEffort => "best-effort",
    }
}

record! {
    exported named host RuntimeObservationExporterRegistration {
        readonly exporter: ObservationExporterPlugin => "exporter";
        readonly ownership: RuntimeObservationExporterRegistrationOwnershipValue => "ownership";
        readonly requirement: RuntimeObservationExporterRegistrationRequirementValue => "requirement";
        readonly boundary: ObservationBoundary => "boundary";
    }
}

record! {
    exported named data ExporterMetadata {
        readonly id: String => "id";
        readonly supported_boundaries: ReadonlyArray<ObservationBoundary> => "supportedBoundaries";
    }
}

literals! {
    internal inline ExporterRegistrationMetadataBase1Argument2Value {
        Exporter => "exporter",
    }
}

record! {
    exported named host ExporterRegistrationMetadata extends [Omit<RuntimeObservationExporterRegistration,
        ExporterRegistrationMetadataBase1Argument2Value>] flatten [base:
        Omit<RuntimeObservationExporterRegistration, ExporterRegistrationMetadataBase1Argument2Value>] {
        readonly exporter: ExporterMetadata => "exporter";
    }
}

publish_schema! {
    emit {
        link(type_only [[ObservationBoundary]] from "../../observation/index.ts");
        link(type_only [[ObservationDeliveryAck], [ObservationDeliveryBatch], [ObservationExportItem]] from
            "./delivery-types.ts");
        section();
        item(ObservationExporterPlugin);
        item(ObservationExporterPluginDefinition);
        item(RuntimeObservationExporterRegistration);
        item(ExporterMetadata);
        item(ExporterRegistrationMetadata);
    }
}
