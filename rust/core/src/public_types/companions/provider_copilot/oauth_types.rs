use super::super::super::*;
use super::super::provider_copilot::common_http::CopilotHttpOptions;
use super::super::provider_copilot::common_store_types::CopilotAccountIdentity;
use super::super::provider_copilot::common_store_types::CopilotAuthFile;
use super::super::provider_copilot::common_store_types::CopilotAuthStore;
use super::super::provider_copilot::common_store_types::CopilotCredentialStore;

record! {
    #[doc = "The scheduler the poll loop waits on, injectable so no test waits real time."]
    #[doc = ""]
    #[doc = "`now` travels with the timer rather than sitting in a second option, because"]
    #[doc = "the two are read together on every iteration: a fake timer that advances"]
    #[doc = "pending callbacks while `Date.now()` stands still would let a test satisfy the"]
    #[doc = "15-minute bound by accident, in either direction. Handing both through one"]
    #[doc = "object makes \"virtual clock\" a single substitution (Properties 11, 12, 14)."]
    exported named host CopilotTimer {
        #[doc = "Schedule `handler` after `ms`; returns whatever handle `clear` accepts."]
        readonly set_timeout:
            JsFn<(Arg<symbols::Handler, JsFn<(), Void>>, Arg<symbols::Ms, f64>), Unknown> => "setTimeout";
        #[doc = "Cancel a handle from {@link CopilotTimer.setTimeout}."]
        readonly clear_timeout: JsFn<(Arg<symbols::Handle, Unknown>,), Void> => "clearTimeout";
        #[doc = "Current time in epoch milliseconds."]
        readonly now: JsFn<(), f64> => "now";
    }
}

record! {
    #[doc = "Settings for both device-flow legs."]
    #[doc = ""]
    #[doc = "Extends {@link CopilotHttpOptions}, so the issuer pin, the deadline and the two"]
    #[doc = "read bounds are the same ones every other Copilot call site uses"]
    #[doc = "(Requirement 4.7). `oauthIssuer` is named rather than called `issuer` because"]
    #[doc = "this package pins THREE origins independently and the field name is what says"]
    #[doc = "which one is being set."]
    exported named host CopilotOAuthOptions
        extends [CopilotHttpOptions]
        flatten [base: CopilotHttpOptions] {
        #[doc = "OAuth issuer base URL; defaults to {@link DEFAULT_COPILOT_OAUTH_ISSUER}."]
        readonly oauth_issuer: String => "oauthIssuer", "Option::is_none";
        #[doc = "OAuth client id; defaults to {@link COPILOT_OAUTH_CLIENT_ID}."]
        readonly client_id: String => "clientId", "Option::is_none";
        #[doc = "Requested scope; defaults to {@link COPILOT_OAUTH_SCOPE}."]
        readonly scope: String => "scope", "Option::is_none";
        #[doc = "Scheduler for the poll wait; defaults to {@link DEFAULT_COPILOT_TIMER}."]
        readonly timer: CopilotTimer => "timer", "Option::is_none";
    }
}

record! {
    #[doc = "A pending device authorization the user has to approve."]
    exported named data CopilotDeviceCode {
        #[doc = "URL to open in a browser. Displayed to the user; never fetched by this SDK."]
        readonly verification_url: String => "verificationUrl";
        #[doc = "One-time code the user types there."]
        readonly user_code: String => "userCode";
        #[doc = "Opaque handle this SDK polls with. Never shown to the user."]
        readonly device_code: String => "deviceCode";
        #[doc = "Seconds to wait between polls, as the server asked."]
        readonly interval_seconds: f64 => "intervalSeconds";
        #[doc = "Seconds until the server retires the code."]
        readonly expires_in_seconds: f64 => "expiresInSeconds";
    }
}

record! {
    #[doc = "Progress reported while a device login runs."]
    exported named host CopilotLoginProgress {
        #[doc = "The code is ready; show it, with {@link COPILOT_DEVICE_LOGIN_WARNING}."]
        readonly on_prompt: JsFn<(Arg<symbols::Code, CopilotDeviceCode>,), Void> => "onPrompt", "Option::is_none";
        #[doc = "Called before each poll, with the interval currently in effect."]
        readonly on_poll:
            JsFn<
                (Arg<symbols::ElapsedMs, f64>, Arg<symbols::IntervalSeconds, f64>),
                Void,
            > => "onPoll", "Option::is_none";
    }
}

record! {
    #[doc = "Result of a completed device login."]
    exported named data CopilotLoginResult {
        #[doc = "Where the credential was written. Always present."]
        readonly location: String => "location";
        #[doc = "GitHub login, when the endpoint discloses one."]
        required_readonly login: MaybeUndefined<String> => "login", "Option::is_none";
        #[doc = "Numeric account id, when the endpoint discloses one."]
        required_readonly account_id: MaybeUndefined<f64> => "accountId", "Option::is_none";
        #[doc = "Granted scope, when the endpoint discloses it."]
        required_readonly scope: MaybeUndefined<String> => "scope", "Option::is_none";
    }
}

union! {
    exported named host AnyCopilotStore {
        CopilotAuthStore(CopilotAuthStore),
        CopilotCredentialStore(CopilotCredentialStore),
    }
}

record! {
    exported named data CopilotStoreSnapshot {
        required_readonly file: MaybeUndefined<CopilotAuthFile> => "file", "Option::is_none";
        readonly revision: Either<String, Null> => "revision";
    }
}

record! {
    #[doc = "What the token leg hands back once the user approves."]
    exported named data CopilotAccessToken {
        readonly access_token: String => "accessToken";
        required_readonly token_type: MaybeUndefined<String> => "tokenType", "Option::is_none";
        required_readonly scope: MaybeUndefined<String> => "scope", "Option::is_none";
        required_readonly account: MaybeUndefined<CopilotAccountIdentity> => "account", "Option::is_none";
    }
}

record! {
    #[doc = "One bounded read of an OAuth response, plus the status it came with."]
    exported named data DeviceJson {
        readonly ok: bool => "ok";
        readonly status: f64 => "status";
        readonly json: Record<String, Unknown> => "json";
        #[doc = "Why the body was not usable JSON, when it was not."]
        readonly parse_error: Unknown => "parseError";
    }
}

publish! {
    emit_0
    imports []
    items [
        CopilotTimer,
        CopilotOAuthOptions,
        CopilotDeviceCode,
        CopilotLoginProgress,
        CopilotLoginResult,
        AnyCopilotStore,
        CopilotStoreSnapshot,
        CopilotAccessToken,
        DeviceJson,
    ]
}

pub mod symbols {
    symbols! {
        Code => "code",
        ElapsedMs => "elapsedMs",
        Handle => "handle",
        Handler => "handler",
        IntervalSeconds => "intervalSeconds",
        Ms => "ms",
    }
}
