//! The engine catalog: which providers exist, which models each offers, and how to build an
//! engine for a provider and model. The UI shows the catalog and switches engines through it,
//! without knowing any provider.

use std::sync::Arc;

use crate::engine::{AgentEngine, AgentError, BoxFuture};
use crate::mock::{MockAgent, MockConfig};

/// One provider the user can pick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provider {
    /// Stable id ("openai", "ollama", "mock").
    pub id: String,
    /// Shown in pickers ("OpenAI", "Ollama").
    pub label: String,
    /// The model chosen when the user picks this provider; `None` until its list is known.
    pub default_model: Option<String>,
    /// Why it can't be used yet ("needs OPENAI_API_KEY"); `None` when it is ready.
    pub missing: Option<String>,
    /// Where it runs and how it is reached; pickers group providers by it.
    pub kind: ProviderKind,
    /// Whether runs can choose how hard its models think ([`crate::Effort`]).
    pub reasoning_effort: bool,
    /// Whether its engine sends the images a message carries to the model.
    pub images: bool,
    /// Where its API key comes from, for providers whose key can be saved in the app
    /// ([`EngineCatalog::set_api_key`]); `None` for the others.
    pub api_key: Option<KeySource>,
}

/// Where a provider's API key comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeySource {
    /// No key yet.
    Missing,
    /// Saved from the app, in the system keychain. Wins over the environment.
    Saved,
    /// Read from this environment variable at start.
    Environment(String),
}

impl Provider {
    /// The sign-in state, for providers used through an account.
    pub fn account(&self) -> Option<&Account> {
        match &self.kind {
            ProviderKind::Account(account) => Some(account),
            _ => None,
        }
    }
}

/// What kind of provider it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    /// A server on this computer (Ollama, LM Studio, llama.cpp).
    Local,
    /// An API reached with a key (OpenAI, an OpenAI-compatible URL).
    Cloud,
    /// Used through the user's own account (GitHub Copilot, a ChatGPT plan).
    Account(Account),
    /// The simulated agent.
    Simulated,
}

/// The sign-in state of a provider that works through an account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Account {
    SignedOut,
    /// `user` names the account ("octocat", "me@example.com").
    SignedIn {
        user: String,
    },
}

/// What a device sign-in asks the user to do: open `url` and type `code`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceCode {
    pub url: String,
    pub code: String,
}

/// Called by a sign-in once it has a code for the user (from the host's runtime).
pub type LoginPrompt = Arc<dyn Fn(DeviceCode) + Send + Sync>;

/// A provider and one of its models.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub provider: String,
    pub model: Option<String>,
}

/// Everything the UI may run.
pub trait EngineCatalog: Send + Sync + 'static {
    /// The providers, in the order pickers list them.
    fn providers(&self) -> Vec<Provider>;

    /// What to select at start.
    fn initial(&self) -> Selection;

    /// An engine for `provider` running `model`. Cheap: no network.
    fn engine(&self, provider: &str, model: &str) -> Result<Arc<dyn AgentEngine>, AgentError>;

    /// The models `provider` offers right now (may ask the server). Runs on the host's runtime.
    fn models(&self, provider: &str) -> BoxFuture<'static, Result<Vec<String>, AgentError>>;

    /// Signs in to `provider`'s account with a device code: calls `prompt` once the code is
    /// known, then waits for the user to approve it, stores the credentials and resolves to the
    /// account's name. Runs on the host's runtime; the host cancels it by dropping it.
    fn login(&self, provider: &str, prompt: LoginPrompt) -> BoxFuture<'static, Result<String, AgentError>> {
        let _ = prompt;
        let error = AgentError::Provider(format!("`{provider}` has no account to sign in to"));
        Box::pin(async move { Err(error) })
    }

    /// Forgets `provider`'s stored credentials.
    fn logout(&self, provider: &str) -> BoxFuture<'static, Result<(), AgentError>> {
        let _ = provider;
        Box::pin(async { Ok(()) })
    }

    /// Saves `provider`'s API key in the system keychain, or forgets the saved one (`None`).
    /// Engines built afterwards use it. Runs on the host's runtime.
    fn set_api_key(&self, provider: &str, key: Option<String>) -> BoxFuture<'static, Result<(), AgentError>> {
        let _ = key;
        let error = AgentError::Provider(format!("`{provider}` takes no API key"));
        Box::pin(async move { Err(error) })
    }

    /// `provider`'s subscription limits right now (asks the server), or `None` when it has none
    /// to report (no subscription, or not signed in). Runs on the host's runtime.
    fn limits(&self, provider: &str) -> Option<BoxFuture<'static, Result<crate::limits::Limits, AgentError>>> {
        let _ = provider;
        None
    }

    /// The reasoning efforts `model` takes, from what the provider already knows (no network:
    /// a model list fetched earlier). Empty when unknown, or for providers that take none.
    fn efforts(&self, provider: &str, model: &str) -> Vec<crate::EffortLevel> {
        let _ = (provider, model);
        Vec::new()
    }
}

/// The simulated agent's id and its one model.
pub const MOCK_PROVIDER: &str = "mock";
pub const MOCK_MODEL: &str = "simulated";

/// A catalog with only the simulated agent, for tests and when nothing else is configured.
#[derive(Debug, Default)]
pub struct MockCatalog {
    config: MockConfig,
}

impl MockCatalog {
    pub fn new(config: MockConfig) -> Self {
        MockCatalog { config }
    }

    /// The simulated provider, as other catalogs list it too.
    pub fn provider() -> Provider {
        Provider {
            id: MOCK_PROVIDER.into(),
            label: "Simulated".into(),
            default_model: Some(MOCK_MODEL.into()),
            missing: None,
            kind: ProviderKind::Simulated,
            reasoning_effort: false,
            // It ignores what a message carries, so scenes and tests can send images.
            images: true,
            api_key: None,
        }
    }

    /// Its engine, for any catalog that offers it.
    pub fn engine_with(config: MockConfig, model: &str) -> Result<Arc<dyn AgentEngine>, AgentError> {
        if model == MOCK_MODEL {
            Ok(Arc::new(MockAgent::new(config)))
        } else {
            Err(AgentError::Provider(format!("the simulated agent has no model `{model}`")))
        }
    }
}

impl EngineCatalog for MockCatalog {
    fn providers(&self) -> Vec<Provider> {
        vec![Self::provider()]
    }

    fn initial(&self) -> Selection {
        Selection { provider: MOCK_PROVIDER.into(), model: Some(MOCK_MODEL.into()) }
    }

    fn engine(&self, provider: &str, model: &str) -> Result<Arc<dyn AgentEngine>, AgentError> {
        if provider != MOCK_PROVIDER {
            return Err(AgentError::Provider(format!("unknown provider `{provider}`")));
        }
        Self::engine_with(self.config, model)
    }

    fn models(&self, _provider: &str) -> BoxFuture<'static, Result<Vec<String>, AgentError>> {
        Box::pin(async { Ok(vec![MOCK_MODEL.to_owned()]) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mock_catalog_builds_only_its_own_engine() {
        let c = MockCatalog::new(MockConfig::instant());
        let initial = c.initial();
        assert_eq!(initial.provider, MOCK_PROVIDER);
        assert_eq!(c.engine(MOCK_PROVIDER, MOCK_MODEL).map(|e| e.name().to_owned()), Ok("mock".to_owned()));
        assert!(c.engine("openai", MOCK_MODEL).is_err());
        assert!(c.engine(MOCK_PROVIDER, "gpt").is_err());
    }
}
