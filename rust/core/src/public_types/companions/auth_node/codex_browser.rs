use super::super::super::*;
use super::super::provider_codex::oauth_types::CodexOAuthOptions;

record! {
    #[doc = "Settings for {@link runBrowserLogin}."]
    exported named host CodexBrowserLoginOptions
        extends [CodexOAuthOptions]
        flatten [base: CodexOAuthOptions] {
        #[doc = "Loopback port to listen on. Defaults to 1455, the port the Codex OAuth"]
        #[doc = "client registers; another port only works with an issuer that accepts it."]
        readonly port: f64 => "port", "Option::is_none";
        #[doc = "Restrict sign-in to one ChatGPT workspace (account) id."]
        readonly workspace_id: String => "workspaceId", "Option::is_none";
        #[doc = "Give up when no sign-in completes within this long. Defaults to 15 minutes."]
        readonly timeout_ms: f64 => "timeoutMs", "Option::is_none";
    }
}

record! {
    internal inline host CodexBrowserLoginProgressOnPromptPrompt {
        readonly url: String => "url";
    }
}

record! {
    #[doc = "Progress reported while a browser login runs."]
    exported named host CodexBrowserLoginProgress {
        #[doc = "The callback listener is up: show this URL and open it in the browser."]
        mutable on_prompt:
            JsFn<
                (Arg<symbols::Prompt, CodexBrowserLoginProgressOnPromptPrompt>,),
                Void,
            > => "onPrompt", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        CodexBrowserLoginOptions,
        CodexBrowserLoginProgress,
    ]
}

pub mod symbols {
    symbols! {
        Prompt => "prompt",
    }
}
