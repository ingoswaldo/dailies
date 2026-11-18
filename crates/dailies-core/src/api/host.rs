//! The host itself (ADR-0001): what quitting it stops.

use dailies_domain::session::SetupState;

use super::sessions::terminals;
use super::{ApiError, Core};
use crate::store::SessionEntry;
use crate::view_models::{QuitView, SessionView};

impl Core {
    /// What quitting the host stops, for the user to confirm: each session whose
    /// environment has processes up, crashing ones included, with its processes, which the
    /// next host starts again (SE-7); each session whose agent runs, which the next host
    /// doesn't start again, single sessions included; and each session whose setup is
    /// running, which quitting interrupts, so it fails. Empty when nothing runs.
    pub async fn quit_stops(&self) -> Result<QuitView, ApiError> {
        let entries = self.store.run(|store| store.sessions()).await?;
        let environments = self.environments();
        let agents = self.agent_runners();
        let shells = self.shells();
        let sessions = entries
            .iter()
            .filter_map(|entry| {
                let record = match entry {
                    SessionEntry::Worktree(record) => record,
                    SessionEntry::Single(row) => {
                        let terminals = terminals(&agents, &shells, row.id);
                        let is_agent_running =
                            terminals.agent.is_some_and(|agent| agent.exit().is_none());
                        return is_agent_running.then(|| {
                            SessionView::single(row, terminals, self.agent_states.state(row.id))
                        });
                    }
                };
                let environment = environments
                    .get(&record.row.id)
                    .filter(|group| !group.is_empty());
                let terminals = terminals(&agents, &shells, record.row.id);
                let is_agent_running = terminals.agent.is_some_and(|agent| agent.exit().is_none());
                let is_creating = record.row.setup == SetupState::Creating;
                (environment.is_some() || is_agent_running || is_creating).then(|| {
                    SessionView::new(
                        record,
                        environment,
                        terminals,
                        self.agent_states.state(record.row.id),
                        self.proxy_port,
                    )
                })
            })
            .collect();
        Ok(QuitView { sessions })
    }
}
