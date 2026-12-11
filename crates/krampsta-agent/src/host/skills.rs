//! The host's side of adding a skill: fetching it (`Toolbox::fetch_skill`) and writing it
//! (`Toolbox::install_skill`) off the UI thread, back through [`AgentHost::drain_skills`].

use std::sync::Arc;

use super::AgentHost;
use crate::{AgentError, FetchedSkill, SkillStep, Toolbox};

/// The answer to [`AgentHost::fetch_skill`] or [`AgentHost::install_skill`], tagged with the
/// number the caller gave the request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillAnswer {
    pub ask: u64,
    pub result: Result<SkillStep, String>,
}

impl AgentHost {
    /// Fetches the skill at `url` through `tools`, writing nothing.
    pub fn fetch_skill(&mut self, tools: Option<Arc<dyn Toolbox>>, ask: u64, url: String) -> Result<(), AgentError> {
        self.skill_job(tools, ask, move |tools| tools.fetch_skill(&url).map(SkillStep::Fetched))
    }

    /// Writes `skill` in the project of `tools`.
    pub fn install_skill(
        &mut self,
        tools: Option<Arc<dyn Toolbox>>,
        ask: u64,
        skill: FetchedSkill,
    ) -> Result<(), AgentError> {
        self.skill_job(tools, ask, move |tools| {
            tools
                .install_skill(&skill)
                .map(|()| SkillStep::Installed { name: skill.name.clone(), dir: skill.dir.clone() })
        })
    }

    fn skill_job(
        &mut self,
        tools: Option<Arc<dyn Toolbox>>,
        ask: u64,
        job: impl FnOnce(&dyn Toolbox) -> Result<SkillStep, String> + Send + 'static,
    ) -> Result<(), AgentError> {
        let (tx, notify) = (self.skills_tx.clone(), self.notify.clone());
        let Some(tools) = tools else {
            if tx.send(SkillAnswer { ask, result: Err("open a project folder first".into()) }).is_ok() {
                notify();
            }
            return Ok(());
        };
        self.runtime()?.spawn(async move {
            let done = tokio::task::spawn_blocking(move || job(tools.as_ref()));
            let result = done.await.unwrap_or_else(|e| Err(format!("adding the skill stopped abnormally: {e}")));
            if tx.send(SkillAnswer { ask, result }).is_ok() {
                notify();
            }
        });
        Ok(())
    }

    /// Takes every answer to [`fetch_skill`](Self::fetch_skill) and
    /// [`install_skill`](Self::install_skill), without blocking.
    pub fn drain_skills(&mut self) -> Vec<SkillAnswer> {
        self.skills_rx.try_iter().collect()
    }
}
