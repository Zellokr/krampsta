//! The provider, model and effort of the sessions of another machine. Each machine has its own
//! [`EngineChoice`], over the providers its server can run (which come with its status), shared
//! by its sessions as this machine's is by its own. Its model lists are asked of the machine
//! ([`Machines::models`](krampsta_agent::Machines::models)) and come back with its status; the
//! efforts each model takes come with them. Nothing is built here: the selection travels with
//! each prompt, and the machine runs it.

use std::collections::HashMap;

use krampsta_agent::{Effort, MachineState, MachineStatus, RemoteModel};
use krampsta_core::SessionId;

use crate::picker::{EngineChoice, Models, Picker};
use crate::state::KrampstaApp;

/// Whose providers a picker chooses among.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    /// This machine's: settings, and the sessions here.
    Here,
    /// The machine at this address: its sessions.
    Machine(String),
}

/// Each machine's choice, by address, and what its model lists said.
#[derive(Default)]
pub struct MachineEngines {
    pub choices: HashMap<String, EngineChoice>,
    /// Each machine's models, by provider, as its status last brought them.
    lists: HashMap<String, HashMap<String, Result<Vec<RemoteModel>, String>>>,
    /// What a machine not heard from yet shows: no providers.
    none: EngineChoice,
}

impl KrampstaApp {
    /// Whose providers `session`'s composer chooses among.
    pub fn engines_of(&self, session: SessionId) -> At {
        self.machine_of(session).map_or(At::Here, |address| At::Machine(address.to_owned()))
    }

    /// The choice `at` shows.
    pub fn choice(&self, at: &At) -> &EngineChoice {
        match at {
            At::Here => &self.engine,
            At::Machine(address) => self.remote.engines.choices.get(address).unwrap_or(&self.remote.engines.none),
        }
    }

    /// `toggle_picker` for `at`.
    pub fn toggle_picker_at(&mut self, at: &At, picker: Picker) {
        let At::Machine(address) = at else { return self.toggle_picker(picker) };
        let Some(choice) = self.remote.engines.choices.get(address) else { return };
        if choice.open == Some(picker) {
            self.close_picker();
            return;
        }
        let ask = picker.is_model() && choice.wants_models();
        self.close_picker();
        if ask {
            self.ask_models(address);
        }
        if let Some(choice) = self.remote.engines.choices.get_mut(address) {
            choice.open = Some(picker);
        }
    }

    /// `choose_provider` for `at`.
    pub fn choose_provider_at(&mut self, at: &At, id: &str) {
        let At::Machine(address) = at else { return self.choose_provider(id) };
        self.close_picker();
        let Some(choice) = self.remote.engines.choices.get_mut(address) else { return };
        if id == choice.selection.provider || !choice.usable().any(|p| p.id == id) {
            return;
        }
        choice.point_at(id);
        if choice.wants_models() {
            self.ask_models(address);
        }
        self.settle_machine(address);
    }

    /// `choose_model` for `at`.
    pub fn choose_model_at(&mut self, at: &At, model: &str) {
        let At::Machine(address) = at else { return self.choose_model(model) };
        self.close_picker();
        let Some(choice) = self.remote.engines.choices.get_mut(address) else { return };
        if choice.lists(model) {
            choice.selection.model = Some(model.to_owned());
            self.settle_machine(address);
        }
    }

    /// `choose_effort` for `at`.
    pub fn choose_effort_at(&mut self, at: &At, effort: Option<Effort>) {
        let At::Machine(address) = at else { return self.choose_effort(effort) };
        self.close_picker();
        if let Some(choice) = self.remote.engines.choices.get_mut(address) {
            choice.effort = effort;
        }
    }

    /// Takes in the machines' providers and model lists, as their statuses bring them. A
    /// selection that can't run there moves to one that can, and a provider with no model list
    /// yet has it asked for.
    pub(crate) fn land_machine_engines(&mut self, statuses: &[MachineStatus]) {
        let engines = &mut self.remote.engines;
        engines.choices.retain(|address, _| statuses.iter().any(|s| s.address == *address));
        engines.lists.retain(|address, _| statuses.iter().any(|s| s.address == *address));
        let mut ask = Vec::new();
        for status in statuses {
            let choice = engines.choices.entry(status.address.clone()).or_default();
            choice.providers.clone_from(&status.providers);
            for (provider, models) in &status.models {
                let state = match models {
                    Ok(list) => Models::Ready(list.iter().map(|m| m.name.clone()).collect()),
                    Err(why) => Models::Failed(why.clone()),
                };
                choice.models.insert(provider.clone(), state);
            }
            engines.lists.insert(status.address.clone(), status.models.clone());
            if let Some(id) = choice.fallback() {
                choice.point_at(&id);
            }
            let connected = matches!(status.state, MachineState::Connected { .. });
            if connected && !choice.selection.provider.is_empty() && choice.current_models().is_none() {
                ask.push(status.address.clone());
            }
        }
        for address in ask {
            self.ask_models(&address);
        }
        let addresses: Vec<String> = statuses.iter().map(|s| s.address.clone()).collect();
        for address in addresses {
            self.settle_machine(&address);
        }
    }

    /// Asks `address` for the models of the provider its choice has selected.
    fn ask_models(&mut self, address: &str) {
        let Some(source) = self.machines.source.clone() else { return };
        let Some(choice) = self.remote.engines.choices.get_mut(address) else { return };
        let provider = choice.selection.provider.clone();
        let state = match source.models(address, &provider) {
            Ok(()) => Models::Loading,
            Err(why) => Models::Failed(why),
        };
        choice.models.insert(provider, state);
    }

    /// What `address`'s selection lacks, its model if it has none and its list came, and the
    /// efforts the model takes there.
    fn settle_machine(&mut self, address: &str) {
        let name = self.machines.list.iter().find(|m| m.status.address == address).map_or(address, |m| m.status.name());
        let name = name.to_owned();
        let engines = &mut self.remote.engines;
        let Some(choice) = engines.choices.get_mut(address) else { return };
        if choice.selection.model.is_none()
            && let Some(Models::Ready(list)) = choice.current_models()
        {
            choice.selection.model = list.first().cloned();
        }
        choice.remember_current();
        let models = engines.lists.get(address).and_then(|l| l.get(&choice.selection.provider));
        let model = choice.selection.model.as_deref();
        choice.efforts = match (models, model) {
            (Some(Ok(list)), Some(model)) if choice.takes_effort() => {
                list.iter().find(|m| m.name == model).map(|m| m.efforts.clone()).unwrap_or_default()
            }
            _ => Vec::new(),
        };
        choice.keep_effort_known();
        choice.problem = if choice.providers.is_empty() {
            Some(format!("{name} hasn't said which providers it has yet."))
        } else if choice.usable().next().is_none() {
            Some(format!("No provider can run on {name}: give it a key or sign in there."))
        } else if choice.selection.model.is_none() {
            Some(format!("Choose a model for {}.", choice.provider_label()))
        } else {
            None
        };
    }
}
