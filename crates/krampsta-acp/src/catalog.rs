//! The agents of `agents.json` as providers: [`WithAgents`] wraps the app's catalog and adds
//! one provider per agent (`acp:<id>`, under "Agents" in the pickers), each with one model. Each
//! agent keeps one engine, so switching away and back keeps its sessions' agents running.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use krampsta_agent::{
    AgentEngine, AgentError, BoxFuture, EffortLevel, EngineCatalog, LoginPrompt, Provider, ProviderKind, Selection,
};

use crate::config::{self, AgentConfig};
use crate::engine::AcpEngine;

/// How an agent's provider id starts.
pub const PREFIX: &str = "acp:";
/// An agent's one model: it picks its own.
pub const MODEL: &str = "agent";

/// The configured agents, and the engine each has made.
#[derive(Default)]
pub struct AcpAgents {
    agents: Vec<(String, AgentConfig)>,
    engines: Mutex<HashMap<String, Arc<AcpEngine>>>,
    problem: Option<String>,
}

impl AcpAgents {
    /// The agents in the user's `agents.json`; a file that can't be read is kept as a problem
    /// to show, with no agents.
    pub fn load() -> Self {
        match config::path().map(|p| config::load(&p)) {
            Some(Ok(agents)) => Self::from_agents(agents),
            Some(Err(problem)) => AcpAgents { problem: Some(problem), ..Self::default() },
            None => Self::default(),
        }
    }

    pub fn from_agents(agents: Vec<(String, AgentConfig)>) -> Self {
        AcpAgents { agents, ..Self::default() }
    }

    /// Why `agents.json` gave no agents, if it couldn't be read.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    fn find(&self, provider: &str) -> Option<&(String, AgentConfig)> {
        let id = provider.strip_prefix(PREFIX)?;
        self.agents.iter().find(|(key, _)| key == id)
    }

    fn label(id: &str, agent: &AgentConfig) -> String {
        agent.name.clone().unwrap_or_else(|| id.to_owned())
    }

    pub fn providers(&self) -> Vec<Provider> {
        self.agents
            .iter()
            .map(|(id, agent)| Provider {
                id: format!("{PREFIX}{id}"),
                label: Self::label(id, agent),
                default_model: Some(MODEL.into()),
                missing: None,
                kind: ProviderKind::Agent,
                reasoning_effort: false,
                // The engine sends a picture to an agent that takes them, and says so otherwise.
                images: true,
                api_key: None,
            })
            .collect()
    }

    pub fn engine(&self, provider: &str) -> Result<Arc<dyn AgentEngine>, AgentError> {
        let (id, agent) =
            self.find(provider).ok_or_else(|| AgentError::Provider(format!("unknown agent `{provider}`")))?;
        let mut engines = self.engines.lock().unwrap_or_else(PoisonError::into_inner);
        let engine = engines
            .entry(id.clone())
            .or_insert_with(|| Arc::new(AcpEngine::new(&Self::label(id, agent), agent.clone())));
        Ok(engine.clone())
    }
}

/// A catalog with the agents added to `inner`'s providers.
pub struct WithAgents {
    inner: Arc<dyn EngineCatalog>,
    agents: AcpAgents,
}

impl WithAgents {
    pub fn new(inner: Arc<dyn EngineCatalog>, agents: AcpAgents) -> Self {
        WithAgents { inner, agents }
    }
}

impl EngineCatalog for WithAgents {
    fn providers(&self) -> Vec<Provider> {
        let mut providers = self.inner.providers();
        providers.extend(self.agents.providers());
        providers
    }

    fn initial(&self) -> Selection {
        self.inner.initial()
    }

    fn engine(&self, provider: &str, model: &str) -> Result<Arc<dyn AgentEngine>, AgentError> {
        if provider.starts_with(PREFIX) { self.agents.engine(provider) } else { self.inner.engine(provider, model) }
    }

    fn models(&self, provider: &str) -> BoxFuture<'static, Result<Vec<String>, AgentError>> {
        if provider.starts_with(PREFIX) {
            return Box::pin(async { Ok(vec![MODEL.to_owned()]) });
        }
        self.inner.models(provider)
    }

    fn login(&self, provider: &str, prompt: LoginPrompt) -> BoxFuture<'static, Result<String, AgentError>> {
        self.inner.login(provider, prompt)
    }

    fn logout(&self, provider: &str) -> BoxFuture<'static, Result<(), AgentError>> {
        self.inner.logout(provider)
    }

    fn set_api_key(&self, provider: &str, key: Option<String>) -> BoxFuture<'static, Result<(), AgentError>> {
        self.inner.set_api_key(provider, key)
    }

    fn efforts(&self, provider: &str, model: &str) -> Vec<EffortLevel> {
        if provider.starts_with(PREFIX) { Vec::new() } else { self.inner.efforts(provider, model) }
    }
}

#[cfg(test)]
mod tests {
    use krampsta_agent::MockCatalog;

    use super::*;

    fn agents() -> AcpAgents {
        let claude = AgentConfig {
            name: Some("Claude Code".into()),
            command: "npx".into(),
            args: Vec::new(),
            env: Default::default(),
        };
        let gemini = AgentConfig { name: None, command: "gemini".into(), args: Vec::new(), env: Default::default() };
        AcpAgents::from_agents(vec![("claude".into(), claude), ("gemini".into(), gemini)])
    }

    #[test]
    fn agents_join_the_catalog_as_providers_with_one_model() {
        let catalog = WithAgents::new(Arc::new(MockCatalog::default()), agents());
        let providers = catalog.providers();
        let added: Vec<(&str, &str)> = providers
            .iter()
            .filter(|p| p.kind == ProviderKind::Agent)
            .map(|p| (p.id.as_str(), p.label.as_str()))
            .collect();
        assert_eq!(added, [("acp:claude", "Claude Code"), ("acp:gemini", "gemini")]);
        assert!(providers.iter().any(|p| p.kind == ProviderKind::Simulated), "the inner catalog's stay");
        assert_eq!(catalog.initial(), MockCatalog::default().initial());
        let models =
            tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(catalog.models("acp:claude"));
        assert_eq!(models.unwrap(), [MODEL]);
        assert!(catalog.efforts("acp:claude", MODEL).is_empty());
    }

    #[test]
    fn an_agent_keeps_its_engine_and_unknown_ones_are_refused() {
        let catalog = WithAgents::new(Arc::new(MockCatalog::default()), agents());
        let a = catalog.engine("acp:claude", MODEL).unwrap();
        let b = catalog.engine("acp:claude", "anything").unwrap();
        assert!(Arc::ptr_eq(&a, &b), "the same engine: its sessions' agents stay");
        assert_eq!(a.name(), "Claude Code");
        assert!(catalog.engine("acp:nope", MODEL).is_err());
        assert!(catalog.engine(krampsta_agent::MOCK_PROVIDER, krampsta_agent::MOCK_MODEL).is_ok(), "others go inside");
    }
}
