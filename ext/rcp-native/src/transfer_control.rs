use anyhow::{Result, bail};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use tokio::sync::watch;

#[derive(Clone, Copy, PartialEq)]
enum Intent {
    Running,
    Paused,
    Cancelled,
}

pub struct Gate {
    intent: watch::Sender<Intent>,
    acknowledged: AtomicBool,
    pausable: AtomicBool,
}

impl Gate {
    pub fn new() -> Self {
        Self {
            intent: watch::channel(Intent::Running).0,
            acknowledged: AtomicBool::new(false),
            pausable: AtomicBool::new(false),
        }
    }

    pub fn enable_pause(&self) {
        self.pausable.store(true, Ordering::Release);
    }

    pub(super) fn set_paused(&self, paused: bool) -> bool {
        if !self.pausable.load(Ordering::Acquire) {
            return false;
        }
        let mut accepted = false;
        self.intent.send_if_modified(|intent| {
            if *intent == Intent::Cancelled {
                return false;
            }
            accepted = true;
            let next = if paused {
                Intent::Paused
            } else {
                Intent::Running
            };
            if *intent == next {
                return false;
            }
            *intent = next;
            true
        });
        accepted
    }

    fn cancel(&self) {
        self.intent.send_replace(Intent::Cancelled);
    }

    pub(super) fn state(&self) -> &'static str {
        if !self.pausable.load(Ordering::Acquire) {
            return "unavailable";
        }
        match *self.intent.borrow() {
            Intent::Running => "running",
            Intent::Paused if self.acknowledged.load(Ordering::Acquire) => "paused",
            Intent::Paused => "pausing",
            Intent::Cancelled => "unavailable",
        }
    }

    pub async fn checkpoint(&self) -> Result<()> {
        let mut receiver = self.intent.subscribe();
        loop {
            let intent = { *receiver.borrow_and_update() };
            match intent {
                Intent::Running => {
                    self.acknowledged.store(false, Ordering::Release);
                    return Ok(());
                }
                Intent::Paused => {
                    self.acknowledged.store(true, Ordering::Release);
                    receiver.changed().await?;
                }
                Intent::Cancelled => bail!("传输已取消"),
            }
        }
    }
}

struct Active {
    id: u64,
    gate: Arc<Gate>,
}
static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

fn gate(id: u64) -> Option<Arc<Gate>> {
    ACTIVE
        .lock()
        .unwrap()
        .as_ref()
        .filter(|active| active.id == id)
        .map(|active| active.gate.clone())
}

pub fn state(id: u64) -> String {
    gate(id).map_or("unavailable", |gate| gate.state()).into()
}
pub fn set_paused(id: u64, paused: bool) -> bool {
    gate(id).is_some_and(|gate| gate.set_paused(paused))
}
pub fn cancel_active() {
    if let Some(active) = ACTIVE.lock().unwrap().as_ref() {
        active.gate.cancel();
    }
}

struct Scope {
    id: u64,
    gate: Arc<Gate>,
}
impl Scope {
    fn begin(id: u64) -> std::result::Result<Self, String> {
        let mut active = ACTIVE.lock().unwrap();
        if active.is_some() {
            return Err("另一个传输任务仍在运行".into());
        }
        let gate = Arc::new(Gate::new());
        *active = Some(Active {
            id,
            gate: gate.clone(),
        });
        Ok(Self { id, gate })
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        self.gate.cancel();
        let mut active = ACTIVE.lock().unwrap();
        if active.as_ref().is_some_and(|active| active.id == self.id) {
            active.take();
        }
    }
}

pub fn run(
    id: u64,
    job: impl FnOnce(&Gate) -> std::result::Result<(), String>,
) -> std::result::Result<(), String> {
    let scope = Scope::begin(id)?;
    job(&scope.gate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn pause_waits_for_resume_and_cancel_wakes_a_paused_task() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let gate = Arc::new(Gate::new());
            gate.enable_pause();
            assert!(gate.set_paused(true));
            let waiting = {
                let gate = gate.clone();
                tokio::spawn(async move { gate.checkpoint().await })
            };
            tokio::time::timeout(Duration::from_secs(1), async {
                while gate.state() != "paused" {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            assert!(!waiting.is_finished());
            gate.set_paused(false);
            tokio::time::timeout(Duration::from_secs(1), waiting)
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            gate.set_paused(true);
            let waiting = {
                let gate = gate.clone();
                tokio::spawn(async move { gate.checkpoint().await })
            };
            tokio::task::yield_now().await;
            gate.cancel();
            assert!(!gate.set_paused(false));
            assert!(
                tokio::time::timeout(Duration::from_secs(1), waiting)
                    .await
                    .unwrap()
                    .unwrap()
                    .is_err()
            );
        });
    }

    #[test]
    fn completed_task_controls_cannot_pause_the_next_task() {
        let first_id = next_id();
        let first = Scope::begin(first_id).unwrap();
        first.gate.enable_pause();
        assert!(Scope::begin(next_id()).is_err());
        drop(first);
        let next_id = next_id();
        let next = Scope::begin(next_id).unwrap();
        next.gate.enable_pause();
        assert!(!set_paused(first_id, true));
        assert_eq!(state(next_id), "running");
        assert!(set_paused(next_id, true));
        assert_eq!(state(next_id), "pausing");
    }
}
