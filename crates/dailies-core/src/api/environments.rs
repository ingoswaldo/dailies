//! A worktree session's environment (EN-9): stopping, starting and restarting it or one of
//! its processes, their logs, and the events they publish.

use dailies_domain::environment::ProcessName;
use dailies_domain::events::Event;
use dailies_domain::naming::SessionRef;
use tokio::sync::broadcast;
use tracing::warn;

use super::{ApiError, Core, WorktreeCall, parse};
use crate::procs::Follower;
use crate::view_models::{EnvironmentView, EventView, LogLineView, LogsView, SessionView};
use crate::workflows::environment;
use crate::workflows::process_control::{self, Action};
use crate::workflows::stop_start::{self, Stopping};

impl Core {
    /// Restarts `process` of the session `reference` (`<project>/<slug>`) names, or every
    /// process of it when `process` is `None`, on the same ports. Returns once each has
    /// started again.
    pub async fn restart(
        &self,
        reference: &str,
        process: Option<&str>,
    ) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let process: Option<ProcessName> = process.map(parse).transpose()?;
        let record = self.record_for(&reference, WorktreeCall::Restart).await?;
        process_control::run(self, &reference, &record, process.as_ref(), Action::Restart).await?;
        Ok(self.view(&record))
    }

    /// Stops `process` of the session `reference` (`<project>/<slug>`) names, which stays
    /// down until it is started, restarted, or the environment starts again; or, when
    /// `process` is `None`, the whole environment: its processes and its route. Its agent
    /// keeps running either way. A stopped environment stays stopped when the host starts
    /// again. Stopping what is stopped changes nothing.
    pub async fn stop_environment(
        &self,
        reference: &str,
        process: Option<&str>,
    ) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let process: Option<ProcessName> = process.map(parse).transpose()?;
        let record = match &process {
            Some(name) => {
                let record = self.record_for(&reference, WorktreeCall::Stop).await?;
                process_control::run(self, &reference, &record, Some(name), Action::Stop).await?;
                record
            }
            None => stop_start::stop(self, &reference, Stopping::Environment).await?,
        };
        Ok(self.view(&record))
    }

    /// Starts `process` of the session `reference` names on its own port, when it is down;
    /// or, when `process` is `None`, the whole environment: its `before_start` hooks, its
    /// processes and its route, as starting the session does. Never starts its agent.
    /// Starting what runs changes nothing.
    pub async fn start_environment(
        &self,
        reference: &str,
        process: Option<&str>,
    ) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let process: Option<ProcessName> = process.map(parse).transpose()?;
        let record = match &process {
            Some(name) => {
                let record = self.record_for(&reference, WorktreeCall::Start).await?;
                process_control::run(self, &reference, &record, Some(name), Action::Start).await?;
                record
            }
            None => stop_start::start(self, &reference).await?,
        };
        Ok(self.view(&record))
    }

    /// The logs kept of `process` of the session `reference` names, or of every process of
    /// it when `process` is `None`: the lines numbered after `after`, or every line kept
    /// when it is `None`.
    pub async fn logs(
        &self,
        reference: &str,
        process: Option<&str>,
        after: Option<u64>,
    ) -> Result<LogsView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let process: Option<ProcessName> = process.map(parse).transpose()?;
        let record = self.record_for(&reference, WorktreeCall::Logs).await?;
        if let Some(name) = &process
            && !record.ports.contains_key(name)
        {
            return Err(no_process(&reference, name));
        }
        let environments = self.environments();
        let Some(environment) = environments.get(&record.row.id) else {
            return Err(not_running(&reference));
        };
        let since = environment
            .logs()
            .since(process.as_ref(), after.unwrap_or(0));
        Ok(LogsView {
            lines: since.lines.into_iter().map(LogLineView::from).collect(),
            // Never back past what the caller already has.
            next: since.last.max(after.unwrap_or(0)),
        })
    }

    /// Everything the Environment tab shows of the worktree session `reference`
    /// (`<project>/<slug>`) names, as one view: its status, preset, config files and
    /// process source, each process, its database, the env values Dailies wrote next to the
    /// main checkout's, and its setup steps. Reads only; never logged.
    pub async fn environment(&self, reference: &str) -> Result<EnvironmentView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let record = self.record_for(&reference, WorktreeCall::Any).await?;
        environment::view(self, &reference, &record).await
    }

    /// The connection URL of the session database of the session `reference` names: a
    /// `mysql://` URL with the app login its env file has, or a SQLite file's absolute
    /// path. Refused for a session sharing the main checkout's database, or with none. It
    /// holds a password, so it is given only when asked for, and never logged.
    pub async fn database_url(&self, reference: &str) -> Result<String, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let record = self.record_for(&reference, WorktreeCall::Any).await?;
        let id = record.row.id;
        let details = self
            .store
            .run(move |store| store.environment(id))
            .await?
            .database;
        environment::database_url(&reference, &record, details).await
    }

    /// A viewer of the logs of `process` of the session `reference` names, or of every
    /// process of it when `process` is `None`: the lines kept so far, then each line as it
    /// comes, with no gap and no line twice, until the environment stops. A viewer that
    /// never reads holds up no process. For shells in the host's process only.
    pub async fn attach_logs(
        &self,
        reference: &str,
        process: Option<&str>,
    ) -> Result<LogStream, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let process: Option<ProcessName> = process.map(parse).transpose()?;
        let record = self.record_for(&reference, WorktreeCall::Logs).await?;
        if let Some(name) = &process
            && !record.ports.contains_key(name)
        {
            return Err(no_process(&reference, name));
        }
        let environments = self.environments();
        let environment = environments
            .get(&record.row.id)
            .ok_or_else(|| not_running(&reference))?;
        Ok(LogStream(environment.logs().follow(process)))
    }

    /// Everything that happens in the host from now on, such as processes crashing and
    /// starting again, and agents starting and exiting.
    pub fn subscribe(&self) -> Events {
        Events(self.events.subscribe())
    }
}

/// The session has no process `name`.
pub(crate) fn no_process(reference: &SessionRef, name: &ProcessName) -> ApiError {
    ApiError::not_found(format!("{reference} has no process {name}"))
}

/// The session's environment isn't running, so it has no processes to act on.
pub(crate) fn not_running(reference: &SessionRef) -> ApiError {
    ApiError::conflict(format!("{reference} isn't running"))
}

/// The host's events, from when [`Core::subscribe`] was called.
#[derive(Debug)]
pub struct Events(broadcast::Receiver<Event>);

impl Events {
    /// The next event. A subscriber that fell behind skips the events it missed. `None`
    /// once the host has stopped.
    pub async fn next(&mut self) -> Option<EventView> {
        loop {
            match self.0.recv().await {
                Ok(event) => return Some(EventView::from(event)),
                Err(broadcast::error::RecvError::Lagged(missed)) => {
                    warn!(missed, "an event subscriber fell behind and missed events");
                }
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }
}

/// One viewer of an environment's logs. Dropping it detaches.
#[derive(Debug)]
pub struct LogStream(Follower);

impl LogStream {
    /// The next lines, as soon as there is one: first the lines kept so far. `None` once
    /// the environment has stopped and every line is read.
    pub async fn next(&mut self) -> Option<Vec<LogLineView>> {
        self.0
            .next()
            .await
            .map(|lines| lines.into_iter().map(LogLineView::from).collect())
    }
}
