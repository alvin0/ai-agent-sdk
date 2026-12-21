//! Core contract schema for `composition/provider/activation.ts`.

use crate::public_types::contracts::composition::common::errors::RuntimeComponentCloseReport;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::contracts::plugin::provider_plugin::ModelProviderRegistrar;
use crate::public_types::*;

record! {
    exported named host RuntimeProviderRegistrar extends [ModelProviderRegistrar] flatten [base:
        ModelProviderRegistrar] {
        readonly logger: SdkLogger => "logger";
    }
}

record! {
    exported named host ProviderRegistration {
        readonly id: String => "id";
        method close: JsFn<(OptArg<symbols::Deadline, ProviderCleanupDeadline>,),
            RuntimeComponentCloseReport> => "close";
    }
}

record! {
    exported named host ProviderCleanupDeadline {
        readonly at: f64 => "at";
        readonly now: JsFn<(), f64> => "now";
    }
}

record! {
    exported named host ProviderActivationDeadlines {
        readonly startup: ProviderCleanupDeadline => "startup";
        readonly rollback: JsFn<(), ProviderCleanupDeadline> => "rollback";
    }
}

record! {
    exported named host SharedProviderActivation {
        readonly installed: Vec<ProviderRegistration> => "installed";
    }
}

publish_schema! {
    emit {
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        link(type_only [[ModelProviderRegistrar]] from "../../plugin/provider-plugin.ts");
        link(type_only [[ModelRegistry]] from "../../runtime/registry.ts");
        link(type_only [[RuntimeComponentCloseReport]] from "../common/errors.ts");
        link(type_only [[CapturedProvider]] from "./types.ts");
        section();
        binding([type ProviderActivationOptions] "");
        section();
        binding([type CleanupCode] "");
        section();
        item(RuntimeProviderRegistrar);
        item(ProviderRegistration);
        item(ProviderCleanupDeadline);
        item(ProviderActivationDeadlines);
        item(SharedProviderActivation);
    }
}
