//! Portable decisions at the tool policy and approval boundaries.

pub(crate) mod grant;

/// Select exclusive dispatch for a permission handler unless the caller overrides that default.
pub fn rewrites_arguments(explicit: Option<bool>, permission: bool) -> bool {
    explicit.unwrap_or(permission)
}

/// Action selected by a tool's pre-execution policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum PreToolPolicy {
    Proceed = 0,
    Deny = 1,
    Ask = 2,
}

/// How a reply from the approval broker affects the current call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum ApprovalPolicy {
    Allow = 0,
    Deny = 1,
    Abort = 2,
    Invalid = 3,
}

/// How a tool's post-execution policy treats the result.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum PostToolPolicy {
    Accept = 0,
    Replace = 1,
    Block = 2,
}

/// Classifies an interceptor verdict at the pre-execution boundary.
pub fn pre_tool_policy(kind: &str) -> PreToolPolicy {
    match kind {
        "deny" => PreToolPolicy::Deny,
        "ask" => PreToolPolicy::Ask,
        // Preserve the JavaScript dispatcher's default disposition for extensions.
        _ => PreToolPolicy::Proceed,
    }
}

/// Classifies an approval broker reply, rejecting unknown decisions.
pub fn approval_policy(answer: &str) -> ApprovalPolicy {
    match answer {
        "allow" => ApprovalPolicy::Allow,
        "deny" => ApprovalPolicy::Deny,
        "abort" => ApprovalPolicy::Abort,
        _ => ApprovalPolicy::Invalid,
    }
}

/// Classifies an interceptor verdict at the post-execution boundary.
pub fn post_tool_policy(kind: &str) -> PostToolPolicy {
    match kind {
        "accept" => PostToolPolicy::Accept,
        "replace" => PostToolPolicy::Replace,
        // The existing result sanitizer treats all other kinds as blocks.
        _ => PostToolPolicy::Block,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_each_interceptor_disposition() {
        assert_eq!(pre_tool_policy("allow"), PreToolPolicy::Proceed);
        assert_eq!(pre_tool_policy("deny"), PreToolPolicy::Deny);
        assert_eq!(pre_tool_policy("ask"), PreToolPolicy::Ask);
        assert_eq!(pre_tool_policy(""), PreToolPolicy::Proceed);
        assert_eq!(post_tool_policy("accept"), PostToolPolicy::Accept);
        assert_eq!(post_tool_policy("replace"), PostToolPolicy::Replace);
        assert_eq!(post_tool_policy("block"), PostToolPolicy::Block);
        assert_eq!(post_tool_policy(""), PostToolPolicy::Block);
    }

    #[test]
    fn distinguishes_denial_withdrawal_and_invalid_approval() {
        assert_eq!(approval_policy("allow"), ApprovalPolicy::Allow);
        assert_eq!(approval_policy("deny"), ApprovalPolicy::Deny);
        assert_eq!(approval_policy("abort"), ApprovalPolicy::Abort);
        assert_eq!(approval_policy("allow\0"), ApprovalPolicy::Invalid);
        assert_eq!(approval_policy("Allow"), ApprovalPolicy::Invalid);
        assert_eq!(approval_policy(""), ApprovalPolicy::Invalid);
    }
}
