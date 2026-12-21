//! Core contract schema for `composition/provider/activation-host.ts`.

use crate::public_types::contracts::composition::provider::activation::ProviderActivationDeadlines;
use crate::public_types::contracts::composition::provider::activation::ProviderRegistration;
use crate::public_types::contracts::composition::provider::activation::SharedProviderActivation;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::contracts::plugin::provider_plugin::AdapterRegistrationHandle;
use crate::public_types::*;

literals! {
    exported named CleanupCode {
        CAPABILITYCLEANUPFAILED => "CAPABILITY_CLEANUP_FAILED",
        PROVIDERCLEANUPASYNCUNSUPPORTED => "PROVIDER_CLEANUP_ASYNC_UNSUPPORTED",
        CAPABILITYCLEANUPTIMEOUT => "CAPABILITY_CLEANUP_TIMEOUT",
    }
}

union! {
    internal inline host ProviderActivationOptionsSignalUnion {
        AbortSignal(Box<AbortSignal>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host ProviderActivationOptionsDeadlinesUnion {
        ProviderActivationDeadlines(Box<ProviderActivationDeadlines>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host ProviderActivationOptionsSharedUnion {
        SharedProviderActivation(Box<SharedProviderActivation>),
        Undefined(Undefined),
    }
}

record! {
    exported named host ProviderActivationOptions {
        readonly signal: ProviderActivationOptionsSignalUnion => "signal", "Option::is_none";
        readonly deadlines: ProviderActivationOptionsDeadlinesUnion => "deadlines", "Option::is_none";
        readonly shared: ProviderActivationOptionsSharedUnion => "shared", "Option::is_none";
    }
}

record! {
    internal named data ActivationProvider {
        readonly id: String => "id";
        readonly routes: ReadonlyArray<String> => "routes";
    }
}

record! {
    internal named host ActivationInput {
        readonly provider: ActivationProvider => "provider";
        readonly logger: SdkLogger => "logger";
        readonly options: ProviderActivationOptions => "options";
        readonly installed: Vec<ProviderRegistration> => "installed";
        readonly index: f64 => "index";
        readonly embedding: bool => "embedding";
    }
}

union! {
    internal inline host ProviderActivationHostInstallRegisterResultUnion {
        Branch1(Box<Group<JsFn<(), Void>>>),
        Undefined(Undefined),
    }
}

record! {
    exported named host ProviderActivationHost {
        method install: JsFn<(Arg<symbols::Register, JsFn<(),
            ProviderActivationHostInstallRegisterResultUnion>>,), Void> => "install";
        method setup: JsFn<(Arg<symbols::Invoke, JsFn<(), Unknown>>,), Void> => "setup";
        method close_generation: JsFn<(), Void> => "closeGeneration";
        method register_routes: JsFn<(Arg<symbols::Input, ReadonlyArray<String>>, Arg<symbols::Register,
            JsFn<(Arg<symbols::Routes, ReadonlyArray<String>>,), AdapterRegistrationHandle>>,),
            AdapterRegistrationHandle> => "registerRoutes";
        method r#use: JsFn<(Arg<symbols::Register, JsFn<(), JsFn<(), Void>>>,), JsFn<(), Void>> => "use";
    }
}

record! {
    internal inline host ProviderActivationHostFields {
        readonly logger: SdkLogger => "logger";
    }
}

publish_schema! {
    emit {
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        link(type_only [[AdapterRegistrationHandle]] from "../../plugin/provider-plugin.ts");
        section();
        binding([type RuntimeComponentCloseReport] "");
        section();
        link(type_only [[ProviderActivationDeadlines], [ProviderRegistration], [SharedProviderActivation]]
            from "./activation.ts");
        section();
        item(CleanupCode);
        section();
        item(ProviderActivationOptions);
        item(ActivationProvider);
        item(ActivationInput);
        section();
        item(ProviderActivationHost);
        section();
        fields(ProviderActivationHostFields);
    }
}
