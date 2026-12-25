use crate::{Error, Result};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

/// Progreso compartido de una tarea. Lo leen a la vez el núcleo y la interfaz.
#[derive(Clone, Default)]
pub struct Progress(Arc<Inner>);
#[derive(Default)]
struct Inner {
    stage: Mutex<String>,
    done: AtomicU64,
    total: AtomicU64,
    cancel: CancellationToken,
}
impl Progress {
    pub fn stage(&self, s: impl Into<String>) {
        *self.0.stage.lock().unwrap_or_else(|e| e.into_inner()) = s.into();
        self.0.done.store(0, Relaxed);
        self.0.total.store(0, Relaxed);
    }
    pub fn stage_name(&self) -> String {
        self.0.stage.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn set_total(&self, n: u64) {
        self.0.total.store(n, Relaxed);
    }
    pub fn add(&self, n: u64) {
        self.0.done.fetch_add(n, Relaxed);
    }
    pub fn sub(&self, n: u64) {
        self.0.done.fetch_sub(n, Relaxed);
    }
    /// (hecho, total); total 0 = no se sabe.
    pub fn get(&self) -> (u64, u64) {
        (self.0.done.load(Relaxed), self.0.total.load(Relaxed))
    }
    pub fn cancel(&self) {
        self.0.cancel.cancel();
    }
    pub fn check(&self) -> Result<()> {
        if self.0.cancel.is_cancelled() { Err(Error::Cancelled) } else { Ok(()) }
    }
    pub fn token(&self) -> &CancellationToken {
        &self.0.cancel
    }
    /// Corta un futuro en cuanto se cancela la tarea.
    pub async fn guard<T>(&self, f: impl Future<Output = Result<T>>) -> Result<T> {
        tokio::select! { r = f => r, _ = self.0.cancel.cancelled() => Err(Error::Cancelled) }
    }
}
