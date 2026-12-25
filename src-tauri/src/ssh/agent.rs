//! Agent SSH du système. Les clés privées n'en sortent jamais.

use russh::keys::agent::client::{AgentClient, AgentStream};

type Agent = AgentClient<Box<dyn AgentStream + Send + Unpin>>;

#[cfg(unix)]
pub async fn open() -> Option<Agent> {
    AgentClient::connect_env().await.ok().map(AgentClient::dynamic)
}

/// L'agent d'OpenSSH d'abord, puis Pageant.
#[cfg(windows)]
pub async fn open() -> Option<Agent> {
    if let Ok(agent) = AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await {
        return Some(agent.dynamic());
    }
    AgentClient::connect_pageant().await.ok().map(AgentClient::dynamic)
}
