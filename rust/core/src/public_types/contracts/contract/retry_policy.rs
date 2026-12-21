//! Core contract schema for `contract/retry-policy.ts`.

use crate::public_types::*;

record! {
    #[doc = "Bounded exponential backoff with symmetric jitter around each local delay."]
    exported named data BackoffConfig {
        #[doc = "First local backoff delay in milliseconds (default 500)."]
        mutable initial_delay_ms: f64 => "initialDelayMs", "Option::is_none";
        #[doc = "Ceiling on any locally scheduled or accepted provider delay (default 10000)."]
        mutable max_delay_ms: f64 => "maxDelayMs", "Option::is_none";
        #[doc = "Symmetric random multiplier range around one (default 0.1)."]
        mutable jitter_ratio: f64 => "jitterRatio", "Option::is_none";
    }
}

literals! {
    internal inline NormalRetryPolicyConfigModeValue {
        Normal => "normal",
    }
}

record! {
    #[doc = "Bounded transient retry behaviour for one route."]
    exported named data NormalRetryPolicyConfig {
        #[doc = "Retry only the configured transient failure codes."]
        mutable mode: NormalRetryPolicyConfigModeValue => "mode";
        #[doc = "Maximum retries AFTER the first attempt (default 5)."]
        mutable max_retries: f64 => "maxRetries", "Option::is_none";
        #[doc = "Failure codes eligible under this policy."]
        mutable retryable_codes: ReadonlyArray<String> => "retryableCodes", "Option::is_none";
        mutable backoff: BackoffConfig => "backoff", "Option::is_none";
    }
}

literals! {
    internal inline AlwaysRetryPolicyConfigModeValue {
        Always => "always",
    }
}

record! {
    #[doc = "Unbounded retry for every failure on one route."]
    #[doc = ""]
    #[doc = "For long-running unattended work where giving up is worse than waiting."]
    #[doc = "Bounded only by cancellation. The retry decorator therefore requires the"]
    #[doc = "model request to carry an AbortSignal when this mode is selected."]
    exported named data AlwaysRetryPolicyConfig {
        mutable mode: AlwaysRetryPolicyConfigModeValue => "mode";
        mutable backoff: BackoffConfig => "backoff", "Option::is_none";
    }
}

union! {
    #[doc = "Retry policy configuration for one provider route."]
    exported named data RetryPolicyConfig {
        NormalRetryPolicyConfig(Box<NormalRetryPolicyConfig>),
        AlwaysRetryPolicyConfig(Box<AlwaysRetryPolicyConfig>),
    }
}

record! {
    #[doc = "Fully resolved backoff shared by both modes."]
    exported named data ResolvedRetryBackoff {
        readonly initial_delay_ms: f64 => "initialDelayMs";
        readonly max_delay_ms: f64 => "maxDelayMs";
        readonly jitter_ratio: f64 => "jitterRatio";
    }
}

record! {
    #[doc = "Fully resolved bounded transient retry policy."]
    exported named data ResolvedNormalRetryPolicy extends [ResolvedRetryBackoff] flatten [base: ResolvedRetryBackoff] {
        readonly mode: NormalRetryPolicyConfigModeValue => "mode";
        readonly max_retries: f64 => "maxRetries";
        readonly retryable_codes: ReadonlyArray<String> => "retryableCodes";
    }
}

record! {
    #[doc = "Fully resolved unbounded retry policy."]
    exported named data ResolvedAlwaysRetryPolicy extends [ResolvedRetryBackoff] flatten [base: ResolvedRetryBackoff] {
        readonly mode: AlwaysRetryPolicyConfigModeValue => "mode";
    }
}

union! {
    #[doc = "Immutable policy, captured when a route is registered."]
    exported named data ResolvedRetryPolicy {
        ResolvedNormalRetryPolicy(Box<ResolvedNormalRetryPolicy>),
        ResolvedAlwaysRetryPolicy(Box<ResolvedAlwaysRetryPolicy>),
    }
}

publish_schema! {
    emit {
        item(BackoffConfig);
        item(NormalRetryPolicyConfig);
        item(AlwaysRetryPolicyConfig);
        item(RetryPolicyConfig);
        item(ResolvedRetryBackoff);
        item(ResolvedNormalRetryPolicy);
        item(ResolvedAlwaysRetryPolicy);
        item(ResolvedRetryPolicy);
    }
}
