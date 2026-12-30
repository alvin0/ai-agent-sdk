use super::{MemberStatus, MemberView, Serialize};
/// The public local address and capabilities at the moment a member joins.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTeamMember {
    /// Address used for delivery.
    pub name: String,
    /// Assigned agent identity.
    pub agent_id: String,
    /// Local for members of a resident team.
    pub kind: &'static str,
    /// Conversation, when the member retains history.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// Lead or peer.
    pub role: &'static str,
    /// Status at attachment.
    pub status: MemberStatus,
    /// In-process for local agents.
    pub protocol: &'static str,
    /// Quiet delivery and wakeup are supported by local agents.
    pub deliveries: [&'static str; 2],
    /// Task specialization, if provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Failure at the time of attachment, normally absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl MemberView<'_> {
    pub(in crate::run_engine::session) fn attachment(&self) -> AgentTeamMember {
        AgentTeamMember {
            name: self.name.into(),
            agent_id: self.agent_id.into(),
            kind: self.kind,
            conversation_id: self.conversation_id.map(str::to_owned),
            role: self.role,
            status: self.status,
            protocol: self.protocol,
            deliveries: self.deliveries,
            description: self.description.map(str::to_owned),
            error: self.error.map(str::to_owned),
        }
    }
}
