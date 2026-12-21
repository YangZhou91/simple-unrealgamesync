use crate::error::AppError;
use crate::services::platform::{self, TrackedProcess};
#[cfg(target_os = "windows")]
use crate::services::platform::background_command;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

pub struct ProcessManager {
    active_cancel: Mutex<Option<CancellationToken>>,
    active_pids: Mutex<Vec<TrackedProcess>>,
}

impl ProcessManager {
    pub fn new() -> Self {
        Self {
            active_cancel: Mutex::new(None),
            active_pids: Mutex::new(Vec::new()),
        }
    }

    #[cfg(target_os = "windows")]
    pub async fn is_process_running(&self, name: &str) -> Result<bool, AppError> {
        let mut cmd = background_command("tasklist");
        let output = cmd
            .args(["/FI", &format!("IMAGENAME eq {}", name), "/NH"])
            .output()
            .await
            .map_err(AppError::ProcessSpawn)?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(stdout.contains(name))
    }

    #[cfg(target_os = "windows")]
    pub async fn kill_process(&self, name: &str) -> Result<(), AppError> {
        let mut cmd = background_command("taskkill");
        let output = cmd
            .args(["/F", "/IM", name])
            .output()
            .await
            .map_err(AppError::ProcessSpawn)?;

        let stderr = String::from_utf8_lossy(&output.stderr);
        // Ignore "process not found" errors
        if !stderr.contains("not found") && !output.status.success() {
            return Err(AppError::Process(format!(
                "taskkill failed: {}",
                stderr.trim()
            )));
        }

        Ok(())
    }

    pub async fn kill_all_tracked(&self) -> Result<(), AppError> {
        let result = self.terminate_tracked().await;

        let mut cancel = self.active_cancel.lock().await;
        if let Some(token) = cancel.take() {
            token.cancel();
        }

        result
    }

    pub async fn stop_all(&self) -> Result<(), AppError> {
        // Cancel the token first (stops p4_sync via tokio::select!)
        {
            let mut cancel = self.active_cancel.lock().await;
            if let Some(token) = cancel.take() {
                token.cancel();
            }
        }

        self.terminate_tracked().await
    }

    async fn terminate_tracked(&self) -> Result<(), AppError> {
        let pids = std::mem::take(&mut *self.active_pids.lock().await);
        let mut first_error = None;
        for process in pids {
            if let Err(error) = platform::kill_tracked(process).await {
                // Continue terminating the other owned groups, then surface the failure.
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
        match first_error {
            Some(error) => Err(AppError::ProcessSpawn(error)),
            None => Ok(()),
        }
    }

    pub async fn set_cancel_token(&self, token: CancellationToken) {
        let mut cancel = self.active_cancel.lock().await;
        *cancel = Some(token);
    }

    pub async fn track_pid(&self, pid: u32) {
        let mut pids = self.active_pids.lock().await;
        pids.push(TrackedProcess::capture(pid));
    }

    pub async fn clear_tracked(&self) {
        let mut pids = self.active_pids.lock().await;
        pids.clear();
        let mut cancel = self.active_cancel.lock().await;
        *cancel = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_track_and_clear_pids() {
        let pm = ProcessManager::new();
        pm.track_pid(1234).await;
        pm.track_pid(5678).await;

        {
            let pids = pm.active_pids.lock().await;
            assert_eq!(vec![1234u32, 5678u32], pids.iter().map(|p| p.pid).collect::<Vec<_>>());
        }

        pm.clear_tracked().await;

        {
            let pids = pm.active_pids.lock().await;
            assert!(pids.is_empty());
        }
    }

    #[tokio::test]
    async fn test_cancel_token_lifecycle() {
        let pm = ProcessManager::new();
        let token = CancellationToken::new();

        pm.set_cancel_token(token.clone()).await;
        assert!(!token.is_cancelled());

        pm.clear_tracked().await;
        // clear_tracked removes the token reference but doesn't cancel it
        assert!(!token.is_cancelled());
    }
}
