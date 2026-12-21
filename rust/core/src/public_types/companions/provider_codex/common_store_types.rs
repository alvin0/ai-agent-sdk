use super::super::super::*;

external! { generic CredentialStore<T> => TypeCredentialStore }

record! {
    #[doc = "OAuth tokens as stored by Codex authentication."]
    exported named data CodexTokens {
        mutable id_token: String => "id_token";
        mutable access_token: String => "access_token";
        mutable refresh_token: String => "refresh_token";
        mutable account_id: Either<String, Null> => "account_id", "Option::is_none";
    }
}

record! {
    #[doc = "Persisted Codex authentication document."]
    exported named data CodexAuthFile {
        mutable login_id: String => "loginId", "Option::is_none";
        mutable auth_mode: String => "auth_mode", "Option::is_none";
        mutable openai_api_key: Either<String, Null> => "OPENAI_API_KEY", "Option::is_none";
        mutable tokens: Either<CodexTokens, Null> => "tokens", "Option::is_none";
        mutable last_refresh: Either<String, Null> => "last_refresh", "Option::is_none";
    }
}

record! {
    #[doc = "@deprecated Marker-free storage contract retained for compatibility."]
    exported named host CodexAuthStore {
        readonly location: String => "location";
        method read: JsFn<(), Promise<Either<CodexAuthFile, Undefined>>> => "read";
        method write: JsFn<(Arg<symbols::File, CodexAuthFile>,), Promise<Void>> => "write";
    }
}

alias! {
    #[doc = "Revision-aware credential storage used by normal runtime composition."]
    exported CodexCredentialStore = CredentialStore<CodexAuthFile>;
}

publish! {
    emit_0
    imports [
        type_only [[CredentialStore]] from "@alvin0/ai-agent-sdk-core/provider";
    ]
    items [
        CodexTokens,
        CodexAuthFile,
        CodexAuthStore,
        CodexCredentialStore,
    ]
}

pub mod symbols {
    symbols! {
        File => "file",
        TypeCredentialStore => "CredentialStore",
    }
}
