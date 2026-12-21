use super::super::super::content::ImageBlock;
use super::super::super::*;
use super::super::provider_codex::common_store_types::CodexAuthStore;
use super::super::provider_codex::common_store_types::CodexCredentialStore;
use super::super::provider_codex::oauth_types::CodexOAuthOptions;

literals! {
    internal inline CodexImageOptionsQuality {
        Auto => "auto",
        Low => "low",
        Medium => "medium",
        High => "high",
    }
}

literals! {
    internal inline CodexImageOptionsSize {
        Auto => "auto",
        Value1024x1024 => "1024x1024",
        Value1536x1024 => "1536x1024",
        Value1024x1536 => "1024x1536",
    }
}

literals! {
    internal inline CodexImageOptionsBackground {
        Auto => "auto",
        Opaque => "opaque",
        Transparent => "transparent",
    }
}

record! {
    #[doc = "Experimental standalone Images transport; separate from Responses native tools."]
    exported named host CodexImageOptions {
        #[doc = "Automatic refresh requires a revisioned store. A legacy store can supply fresh credentials."]
        readonly auth_store: Either<CodexAuthStore, CodexCredentialStore> => "authStore";
        #[doc = "Required image model. Never inferred from the agent's text model or silently replaced."]
        readonly model: String => "model";
        #[doc = "Codex API base; defaults to CODEX_BASE_URL. Only send credentials to a trusted HTTPS host."]
        readonly base_url: String => "baseUrl", "Option::is_none";
        readonly originator: String => "originator", "Option::is_none";
        readonly oauth: CodexOAuthOptions => "oauth", "Option::is_none";
        readonly fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
        #[doc = "Includes credential resolution and response reading. Defaults to 180 seconds."]
        readonly timeout_ms: f64 => "timeoutMs", "Option::is_none";
        #[doc = "Maximum encoded JSON bytes. Standalone defaults to 32 MiB; host tool defaults to 2,000,000 bytes."]
        readonly max_bytes: f64 => "maxBytes", "Option::is_none";
        readonly quality: CodexImageOptionsQuality => "quality", "Option::is_none";
        readonly size: CodexImageOptionsSize => "size", "Option::is_none";
        readonly background: CodexImageOptionsBackground => "background", "Option::is_none";
    }
}

record! {
    exported named host GenerateCodexImageOptions
        extends [CodexImageOptions]
        flatten [base: CodexImageOptions] {
        readonly prompt: String => "prompt";
        readonly signal: AbortSignal => "signal", "Option::is_none";
    }
}

record! {
    exported named data CodexImageResult {
        readonly images: ReadonlyArray<ImageBlock> => "images";
    }
}

publish! {
    emit_0
    imports [
        type_only [[ImageBlock]] from "@alvin0/ai-agent-sdk-core";
        type_only [[CodexAuthStore], [CodexCredentialStore]] from "./auth.ts";
        type_only [[CodexOAuthOptions]] from "./oauth-types.ts";
    ]
    items [
        CodexImageOptions,
        GenerateCodexImageOptions,
        CodexImageResult,
    ]
}

pub mod symbols {
    symbols! {
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
