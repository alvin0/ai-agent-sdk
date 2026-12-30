//! Interpret the portable policy and broker decisions in the typed continuation.
use super::{Answer, BrokerAnswer};
use crate::permission::ApprovalPolicy;
impl From<Answer> for ApprovalPolicy {
    fn from(answer: Answer) -> Self {
        match answer {
            Answer::Allow => Self::Allow,
            Answer::Deny => Self::Deny,
            Answer::Abort => Self::Abort,
            Answer::Abstain => Self::Invalid,
        }
    }
}

impl From<BrokerAnswer> for ApprovalPolicy {
    fn from(answer: BrokerAnswer) -> Self {
        match answer {
            BrokerAnswer::Allow => Self::Allow,
            BrokerAnswer::Deny => Self::Deny,
            BrokerAnswer::Abort => Self::Abort,
            BrokerAnswer::Invalid => Self::Invalid,
        }
    }
}
