//! Startup, stop, exit and updater exclusion share one lock. Registration is
//! complete when the last permit drops, including on a failed spawn.
use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex};

pub(super) const UPDATE_BUSY: &str = "UPDATE_BUSY: 正在启动、停止或退出，请稍后重试。";

#[derive(Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Open,
    Stopping,
    Exiting,
    Updating,
}

#[derive(Default)]
struct State {
    phase: Phase,
    starting: HashSet<String>,
}

#[derive(Default)]
pub(super) struct LaunchGate {
    state: Mutex<State>,
    registered: Condvar,
}

impl LaunchGate {
    pub(super) fn reserve(&self, key: String) -> Result<LaunchPermit<'_>, String> {
        let mut state = self.state.lock().map_err(|_| "无法检查启动状态。")?;
        if state.phase != Phase::Open {
            return Err("STOP_IN_PROGRESS: 正在停止进程，暂时不能启动。".into());
        }
        if !state.starting.insert(key.clone()) {
            return Err("START_IN_PROGRESS: 该命令正在启动。".into());
        }
        Ok(LaunchPermit { gate: self, key })
    }

    pub(super) fn stop_all<T>(
        &self,
        for_exit: bool,
        stop: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        {
            let mut state = self.state.lock().map_err(|_| "无法检查启动状态。")?;
            if state.phase != Phase::Open {
                return Err("STOP_IN_PROGRESS: 正在停止进程。".into());
            }
            state.phase = Phase::Stopping;
            while !state.starting.is_empty() {
                state = self
                    .registered
                    .wait(state)
                    .map_err(|_| "等待进程登记失败。")?;
            }
        }

        // Process operations can block and must run outside the admission lock.
        let result = stop();
        let mut state = self.state.lock().map_err(|_| "无法更新启动状态。")?;
        state.phase = if for_exit && result.is_ok() {
            Phase::Exiting
        } else {
            Phase::Open
        };
        result
    }

    pub(super) fn cancel_exit(&self) -> Result<(), String> {
        let mut state = self.state.lock().map_err(|_| "无法恢复启动状态。")?;
        if state.phase == Phase::Exiting {
            state.phase = Phase::Open;
        }
        Ok(())
    }

    pub(super) fn begin_update(self: &Arc<Self>) -> Result<UpdateHold, String> {
        let mut state = self.state.lock().map_err(|_| UPDATE_BUSY)?;
        if state.phase != Phase::Open || !state.starting.is_empty() {
            return Err(UPDATE_BUSY.into());
        }
        state.phase = Phase::Updating;
        Ok(UpdateHold {
            gate: self.clone(),
            installed: false,
        })
    }
}

pub(super) struct LaunchPermit<'a> {
    gate: &'a LaunchGate,
    key: String,
}

impl Drop for LaunchPermit<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.gate.state.lock() {
            state.starting.remove(&self.key);
            self.gate.registered.notify_all();
        }
    }
}

pub(super) struct UpdateHold {
    gate: Arc<LaunchGate>,
    installed: bool,
}

impl UpdateHold {
    pub(super) fn installed(mut self) {
        self.installed = true;
    }
}

impl Drop for UpdateHold {
    fn drop(&mut self) {
        if !self.installed {
            if let Ok(mut state) = self.gate.state.lock() {
                state.phase = Phase::Open;
            }
        }
    }
}
