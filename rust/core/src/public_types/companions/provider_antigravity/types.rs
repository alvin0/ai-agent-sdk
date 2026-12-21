use super::super::super::*;

external! { generic CredentialStore<T> => TypeCredentialStore }

record! {
    internal inline data AntigravityAuthFileTokens {
        readonly access_token: String => "access_token";
        readonly refresh_token: String => "refresh_token";
        readonly expires_at: f64 => "expires_at";
    }
}

record! {
    internal inline data AntigravityAuthFileAccount {
        readonly email: String => "email", "Option::is_none";
    }
}

record! {
    exported named data AntigravityAuthFile {
        readonly version: Int<1> => "version";
        readonly tokens: AntigravityAuthFileTokens => "tokens";
        readonly project_id: String => "projectId";
        readonly account: AntigravityAuthFileAccount => "account", "Option::is_none";
        readonly client_id: String => "clientId";
        readonly login_id: String => "loginId", "Option::is_none";
        readonly obtained_at: String => "obtainedAt";
    }
}

alias! {
    exported AntigravityCredentialStore = CredentialStore<AntigravityAuthFile>;
}

record! {
    exported named host AntigravityOAuthOptions {
        #[doc = "Host-supplied OAuth client. Required for login; refresh reuses the credential record's clientId."]
        readonly client_id: String => "clientId", "Option::is_none";
        #[doc = "Host-supplied secret, when required by the configured OAuth client. Never persisted in the auth file."]
        readonly client_secret: String => "clientSecret", "Option::is_none";
        readonly authorization_url: String => "authorizationUrl", "Option::is_none";
        readonly token_url: String => "tokenUrl", "Option::is_none";
        readonly user_info_url: String => "userInfoUrl", "Option::is_none";
        readonly base_url: String => "baseUrl", "Option::is_none";
        readonly user_agent: String => "userAgent", "Option::is_none";
        readonly project_id: String => "projectId", "Option::is_none";
        readonly fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly request_timeout_ms: f64 => "requestTimeoutMs", "Option::is_none";
        readonly max_response_bytes: f64 => "maxResponseBytes", "Option::is_none";
        #[doc = "Explicit opt-in for local fixture endpoints."]
        readonly allow_insecure_http: bool => "allowInsecureHttp", "Option::is_none";
    }
}

record! {
    exported named data AntigravityAuthorization {
        readonly url: String => "url";
        readonly state: String => "state";
        readonly verifier: String => "verifier";
        readonly redirect_uri: String => "redirectUri";
        readonly client_id: String => "clientId";
        readonly created_at: f64 => "createdAt";
    }
}

record! {
    internal inline data AntigravityLoginResultAccount {
        readonly email: String => "email", "Option::is_none";
    }
}

record! {
    exported named data AntigravityLoginResult {
        readonly account: AntigravityLoginResultAccount => "account", "Option::is_none";
        readonly project_id: String => "projectId";
    }
}

publish! {
    emit_0
    imports [
        type_only [[CredentialStore]] from "@alvin0/ai-agent-sdk-core/provider";
    ]
    items [
        AntigravityAuthFile,
        AntigravityCredentialStore,
        AntigravityOAuthOptions,
        AntigravityAuthorization,
        AntigravityLoginResult,
    ]
}

pub mod symbols {
    symbols! {
        TypeCredentialStore => "CredentialStore",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
