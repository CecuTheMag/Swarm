//! The worker's side of self-healing (spec 0034): incidents to report and faults to have
//! diagnosed by the network's models, sent over the session's connection when its
//! coordinator takes them (`welcome.heal`).

use protocol::{
    WorkerMessage,
    heal::{Advice, Incident, Report},
};
use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

/// Incidents waiting for a connection, at most; older ones are dropped.
const QUEUED_MAX: usize = 64;

/// Shared by the agent and its sessions.
pub struct HealDesk {
    tx: mpsc::UnboundedSender<WorkerMessage>,
    pub(crate) rx: tokio::sync::Mutex<mpsc::UnboundedReceiver<WorkerMessage>>,
    waiting: Mutex<HashMap<Uuid, oneshot::Sender<Result<Advice, String>>>>,
    open: AtomicBool,
    queued: std::sync::atomic::AtomicUsize,
}

impl std::fmt::Debug for HealDesk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HealDesk")
            .field("open", &self.is_open())
            .finish_non_exhaustive()
    }
}

impl Default for HealDesk {
    fn default() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            tx,
            rx: tokio::sync::Mutex::new(rx),
            waiting: Mutex::default(),
            open: AtomicBool::new(false),
            queued: Default::default(),
        }
    }
}

impl HealDesk {
    /// Whether a session to a coordinator that takes these messages is up now.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    /// Reports `incident` to the coordinator, now or once connected.
    pub fn record(&self, incident: Incident) {
        if self.queued.fetch_add(1, Ordering::SeqCst) >= QUEUED_MAX {
            self.queued.fetch_sub(1, Ordering::SeqCst);
            return;
        }
        let _ = self.tx.send(WorkerMessage::Incident { incident });
    }

    /// Asks the network's models about `report`; their advice, or why there is none.
    pub async fn diagnose(&self, report: Report, wait: Duration) -> Result<Advice, String> {
        if !self.is_open() {
            return Err("no connection to a coordinator that diagnoses".into());
        }
        let request_id = Uuid::new_v4();
        let (tx, rx) = oneshot::channel();
        self.lock().insert(request_id, tx);
        let _ = self.tx.send(WorkerMessage::Diagnose { request_id, report });
        let answer = tokio::time::timeout(wait, rx).await;
        self.lock().remove(&request_id);
        match answer {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err("the connection ended before the answer".into()),
            Err(_) => Err(format!("no answer in {} s", wait.as_secs())),
        }
    }

    fn lock(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<Uuid, oneshot::Sender<Result<Advice, String>>>> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn opened(&self, open: bool) {
        self.open.store(open, Ordering::SeqCst);
        if !open {
            for (_, tx) in self.lock().drain() {
                let _ = tx.send(Err("the connection ended before the answer".into()));
            }
        }
    }

    pub(crate) fn sent(&self, msg: &WorkerMessage) {
        if matches!(msg, WorkerMessage::Incident { .. }) {
            self.queued.fetch_sub(1, Ordering::SeqCst);
        }
    }

    pub(crate) fn answered(&self, request_id: Uuid, answer: Result<Advice, String>) {
        if let Some(tx) = self.lock().remove(&request_id) {
            let _ = tx.send(answer);
        }
    }
}
