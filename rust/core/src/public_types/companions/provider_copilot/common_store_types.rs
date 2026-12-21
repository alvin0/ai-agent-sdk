use super::super::super::*;

external! { generic CredentialStore<T> => TypeCredentialStore }

record! {
    #[doc = "The long-lived GitHub user token, prefixed `ghu_`."]
    #[doc = ""]
    #[doc = "It DOES NOT rotate when it is exchanged for a `Copilot_Api_Token`. That is the"]
    #[doc = "structural difference from Codex's single-use refresh token, and it is why the"]
    #[doc = "credential file is written exactly once at login and only read from then on."]
    exported named data CopilotGitHubToken {
        #[doc = "The token value. Never put this in an error message or a trace."]
        readonly token: String => "token";
        #[doc = "Token type as declared by the endpoint, when present. Diagnostics only."]
        readonly token_type: String => "tokenType", "Option::is_none";
        #[doc = "Granted scope, when the endpoint discloses it. Diagnostics only."]
        readonly scope: String => "scope", "Option::is_none";
    }
}

record! {
    #[doc = "Session identity, limited to what the endpoint actually discloses."]
    exported named data CopilotAccountIdentity {
        readonly login: String => "login", "Option::is_none";
        readonly id: f64 => "id", "Option::is_none";
        readonly name: String => "name", "Option::is_none";
    }
}

record! {
    #[doc = "The persisted credential document."]
    #[doc = ""]
    #[doc = "Four things are deliberately absent, each one a decision:"]
    #[doc = ""]
    #[doc = "- **No `Copilot_Api_Token`.** The short-lived token lives ~25 minutes;"]
    #[doc = "  persisting it adds a write path and a second secret on disk while saving"]
    #[doc = "  nothing, because the next process run almost always has to exchange again."]
    #[doc = "- **No refresh-token field.** There is no refresh token in this model."]
    #[doc = "  `Copilot_Token_Exchange` does not consume the credential, so there is"]
    #[doc = "  nothing to rotate."]
    #[doc = "- **No `last_refresh`.** Codex needs it as a fallback when `exp` is"]
    #[doc = "  unreadable. Copilot reads `expires_at` straight from the exchange response,"]
    #[doc = "  and that response lives in memory rather than in this file, so a"]
    #[doc = "  file-age fallback would have nothing to say."]
    #[doc = "- **No API-key-equivalent config.** This surface rejects personal access"]
    #[doc = "  tokens, so a \"use an API key instead of OAuth\" configuration has no"]
    #[doc = "  situation to represent."]
    exported named data CopilotAuthFile {
        #[doc = "Structure version. Reading a file with an unknown version is an error, not"]
        #[doc = "an implicit migration."]
        readonly version: Int<1> => "version";
        readonly github: CopilotGitHubToken => "github";
        readonly account: CopilotAccountIdentity => "account", "Option::is_none";
        #[doc = "The OAuth client id that minted this token; used to diagnose a 403."]
        readonly client_id: String => "clientId", "Option::is_none";
        #[doc = "Login time, ISO-8601."]
        readonly obtained_at: String => "obtainedAt", "Option::is_none";
    }
}

record! {
    #[doc = "@deprecated Read/write variant, kept only for symmetry with Codex. Normal"]
    #[doc = "runtime composition uses {@link CopilotCredentialStore}."]
    exported named host CopilotAuthStore {
        readonly location: String => "location";
        method read: JsFn<(), Promise<Either<CopilotAuthFile, Undefined>>> => "read";
        method write: JsFn<(Arg<symbols::File, CopilotAuthFile>,), Promise<Void>> => "write";
    }
}

alias! {
    #[doc = "Compare-and-swap variant used by normal runtime composition."]
    exported CopilotCredentialStore = CredentialStore<CopilotAuthFile>;
}

publish! {
    emit_0
    #[doc = "The persisted half of the two-tier Copilot credential contract."]
    #[doc = ""]
    #[doc = "Two tiers, two lifetimes: the long-lived `GitHub_User_Token` lives here and on"]
    #[doc = "disk, and the short-lived `Copilot_Api_Token` obtained from it lives only in"]
    #[doc = "process memory (see `../exchange.ts`). This file describes the first tier and"]
    #[doc = "nothing else."]
    #[doc = ""]
    #[doc = "These types are declared here rather than derived from the Codex contract on"]
    #[doc = "purpose: `CopilotAuthFile` DOES NOT import `CodexAuthFile` and IS NOT an alias"]
    #[doc = "of it. The two credential models differ structurally — Codex rotates a"]
    #[doc = "single-use refresh token, Copilot does not rotate anything — so an alias would"]
    #[doc = "make a false claim that the type checker would then help spread."]
    #[doc = ""]
    #[doc = "@module ai-agent-sdk/providers/copilot/store-types"]
    imports [
        type_only [[CredentialStore]] from "@alvin0/ai-agent-sdk-core/provider";
    ]
    items [
        CopilotGitHubToken,
        CopilotAccountIdentity,
        CopilotAuthFile,
        CopilotAuthStore,
        CopilotCredentialStore,
    ]
}

pub mod symbols {
    symbols! {
        File => "file",
        TypeCredentialStore => "CredentialStore",
    }
}
