//! Core contract schema for `composition/model-catalog/types.ts`.

use crate::public_types::contracts::composition::provider::types::RuntimeProviderInfo;
use crate::public_types::contracts::contract::model_info::ModelCatalogOptions;
surface_use!(crate::public_types::contracts::contract::model_info::ModelCatalogSnapshot);
use crate::public_types::contracts::contract::model_info::ModelCatalogState;
use crate::public_types::contracts::contract::model_info::ModelInfo;
use crate::public_types::contracts::support_safe::error::SupportSafeError;
use crate::public_types::*;

literals! {
    internal inline RuntimeModelCatalogSnapshotBase1Argument2Value {
        Provider => "provider",
    }
}

record! {
    internal inline data RuntimeModelCatalogSnapshotBaseFields {
        readonly state: ModelCatalogState => "state";
        readonly revision: String => "revision";
        readonly models: ReadonlyArray<ModelInfo> => "models";
        readonly observed_at: String => "observedAt";
        readonly expires_at: String => "expiresAt", "Option::is_none";
        readonly retry_at: String => "retryAt", "Option::is_none";
        readonly error: SupportSafeError => "error", "Option::is_none";
    }
}

record! {
    exported named data RuntimeModelCatalogSnapshot extends [Omit<ModelCatalogSnapshot,
        RuntimeModelCatalogSnapshotBase1Argument2Value>] flatten [base: RuntimeModelCatalogSnapshotBaseFields] {
        readonly provider: RuntimeProviderInfo => "provider";
    }
}

record! {
    exported named data ModelCatalogPolicy {
        readonly fresh_ttl_ms: f64 => "freshTtlMs", "Option::is_none";
        readonly stale_ttl_ms: f64 => "staleTtlMs", "Option::is_none";
        readonly failure_retry_ms: f64 => "failureRetryMs", "Option::is_none";
        readonly max_failure_retry_ms: f64 => "maxFailureRetryMs", "Option::is_none";
    }
}

literals! {
    internal inline CapturedModelCatalogOptionsRefreshValue {
        IfStale => "if-stale",
        Force => "force",
    }
}

record! {
    exported named host CapturedModelCatalogOptions extends [ModelCatalogOptions] flatten [base: ModelCatalogOptions] {
        readonly refresh: CapturedModelCatalogOptionsRefreshValue => "refresh";
    }
}

literals! {
    internal inline CatalogGenerationStateValue {
        Static => "static",
        Fresh => "fresh",
        Empty => "empty",
    }
}

record! {
    exported named data CatalogGeneration {
        readonly state: CatalogGenerationStateValue => "state";
        readonly models: ReadonlyArray<ModelInfo> => "models";
    }
}

publish_schema! {
    emit {
        link(type_only [[ModelCatalogOptions], [ModelCatalogSnapshot], [ModelInfo]] from
            "../../contract/model-info.ts");
        link(type_only [[RuntimeProviderInfo]] from "../provider/types.ts");
        item(RuntimeModelCatalogSnapshot);
        item(ModelCatalogPolicy);
        item(CapturedModelCatalogOptions);
        item(CatalogGeneration);
    }
}
