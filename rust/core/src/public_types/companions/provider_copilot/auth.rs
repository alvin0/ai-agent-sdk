use super::super::super::*;
use super::super::provider_copilot::common_store_types::CopilotAuthFile;

publish_exports! {
    emit_0 named [
        [CopilotAccountIdentity],
        [CopilotAuthFile],
        [CopilotAuthStore],
        [CopilotCredentialStore],
        [CopilotGitHubToken],
    ] from "./common/store-types.ts"
}

record! {
    #[doc = "One read of the credential store, carried through a single operation."]
    #[doc = ""]
    #[doc = "`revision` travels with `file` rather than being re-read later, because the"]
    #[doc = "token cache keys on the pair: a file that changed under us has a different"]
    #[doc = "revision even when the token value happens to be identical."]
    exported named data CopilotCredentialSnapshot {
        readonly file: CopilotAuthFile => "file";
        #[doc = "The revision at read time, or `null` for a store with no revisions."]
        readonly revision: Either<String, Null> => "revision";
        #[doc = "The store's human-readable location, named in diagnostics."]
        readonly label: String => "label";
    }
}

publish! {
    emit_1
    imports []
    items [
        CopilotCredentialSnapshot,
    ]
}

record! {
    #[doc = "The part of a `Copilot_Api_Token` that {@link shouldExchange} reads."]
    #[doc = ""]
    #[doc = "Declared here rather than imported so this module owns no dependency on the"]
    #[doc = "exchange module: expiry arithmetic is the whole of what the decision needs, and"]
    #[doc = "`CopilotApiToken` — which carries the token value and the declared endpoint"]
    #[doc = "besides — satisfies this shape structurally, so `shouldExchange` accepts one"]
    #[doc = "with no conversion and there is only ever one declaration of the full type."]
    exported named data CopilotTokenExpiry {
        #[doc = "Expiry instant in epoch MILLISECONDS, derived from the endpoint's `expires_at`."]
        readonly expires_at_ms: f64 => "expiresAtMs";
        #[doc = "The endpoint's `refresh_in` hint, in seconds, when it sent one. Advisory."]
        readonly refresh_in_seconds: f64 => "refreshInSeconds", "Option::is_none";
    }
}

publish! {
    emit_2
    imports []
    items [
        CopilotTokenExpiry,
    ]
}
