//! Native process launch boundary. Business pipelines remain platform-independent.
use std::ffi::OsStr;
use tokio::process::{Child, Command};

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Start each Unix subprocess in its own process group so a cancellation can
/// target the operation's descendants, never the application's own group.
pub fn configure_background(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    #[cfg(unix)]
    cmd.process_group(0);
}

pub fn background_command(program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    configure_background(&mut cmd);
    cmd
}

/// The generation script path is shared by workspace validation and every
/// generator call site. The script is a single argument, never interpolated.
#[cfg(target_os = "windows")]
pub const PROJECT_SCRIPT_NAME: &str = "GenerateProjectFiles.bat";
#[cfg(not(target_os = "windows"))]
pub const PROJECT_SCRIPT_NAME: &str = "GenerateProjectFiles.sh";

pub fn project_script(root: &std::path::Path) -> std::path::PathBuf {
    root.join("UnrealEngine").join(PROJECT_SCRIPT_NAME)
}

pub fn project_command(script: &std::path::Path) -> Command {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = background_command("cmd");
        cmd.arg("/C").arg(script);
        cmd
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut cmd = background_command("bash");
        cmd.arg(script);
        cmd
    }
}

pub fn project_command_label() -> &'static str {
    #[cfg(target_os = "windows")]
    { "cmd /C" }
    #[cfg(not(target_os = "windows"))]
    { "bash" }
}

#[derive(Clone, Copy, Debug)]
pub struct TrackedProcess {
    pub pid: u32,
    #[cfg(target_os = "linux")]
    identity: Option<ProcessIdentity>,
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ProcessIdentity {
    parent: u32,
    group: u32,
    start_time: u64,
}

#[cfg(target_os = "linux")]
fn read_identity(pid: u32) -> Option<ProcessIdentity> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // comm can contain spaces and parentheses. Everything after its last ')'
    // starts at field 3 (state); parent=4, pgrp=5, starttime=22.
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    Some(ProcessIdentity {
        parent: fields.get(1)?.parse().ok()?,
        group: fields.get(2)?.parse().ok()?,
        start_time: fields.get(19)?.parse().ok()?,
    })
}

impl TrackedProcess {
    pub fn capture(pid: u32) -> Self {
        Self {
            pid,
            #[cfg(target_os = "linux")]
            identity: read_identity(pid).filter(|id| {
                pid > 1 && id.parent == std::process::id() && id.group == pid
            }),
        }
    }
}

/// Terminate a verified owned tree. An exited leader or recycled PID is
/// deliberately not signalled: equality of a PID alone isn't ownership.
pub async fn kill_tracked(process: TrackedProcess) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        let output = background_command("taskkill")
            .args(["/F", "/T", "/PID", &process.pid.to_string()])
            .output()
            .await?;
        if !output.status.success() {
            log::warn!("taskkill /F /T /PID {} failed: {}", process.pid,
                String::from_utf8_lossy(&output.stderr).trim());
        }
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    {
        let Some(original) = process.identity else {
            // A still-running direct child without a verified dedicated group
            // is not safely cancellable as a tree. Do not silently signal it.
            if process.pid > 1 && read_identity(process.pid)
                .is_some_and(|id| id.parent == std::process::id())
            {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "child process group was not verified"));
            }
            return Ok(());
        };
        let Some(current) = read_identity(process.pid) else {
            return Ok(());
        };
        if current != original || current.parent != std::process::id()
            || current.group != process.pid || process.pid <= 1
        {
            return Ok(());
        }
        let pid = i32::try_from(process.pid).map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid process group")
        })?;
        // SAFETY: positive group id verified above, only a negative group ID
        // for the operation's own dedicated group is sent to kill(2).
        if unsafe { libc::kill(-pid, libc::SIGKILL) } == 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            Ok(())
        } else {
            Err(error)
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = process;
        Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "process groups unsupported"))
    }
}

/// Cancel a live child even when no ProcessManager is present (e.g. dry-run).
/// Windows preserves the former Child::kill fallback.
pub async fn cancel_child(child: &mut Child) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    if let Some(pid) = child.id() {
        if let Err(error) = kill_tracked(TrackedProcess::capture(pid)).await {
            // Preserve a safe direct-child fallback, but report the tree failure.
            let _ = child.kill().await;
            return Err(error);
        }
    }
    // Reap the leader; a prior group kill may have already terminated it.
    child.kill().await
}

#[cfg(target_os = "linux")]
pub fn workspace_editor_running(root: &std::path::Path) -> std::io::Result<bool> {
    let root = root.canonicalize()?;
    for item in std::fs::read_dir("/proc")? {
        let Ok(item) = item else { continue };
        let Some(pid) = item.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        if pid <= 1 || pid == std::process::id() { continue; }
        let Ok(exe) = std::fs::read_link(item.path().join("exe")) else { continue };
        if exe.starts_with(&root) && exe.file_name().and_then(|s| s.to_str())
            .is_some_and(|s| s == "UnrealEditor" || s.starts_with("UnrealEditor-")) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn owned_group_cancel_preserves_unrelated_child() {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let mut owned = background_command("sh");
        owned.args(["-c", "sleep 60 & echo $!; wait"])
            .stdout(std::process::Stdio::piped()).kill_on_drop(true);
        let mut owned = owned.spawn().unwrap();
        let tracked = TrackedProcess::capture(owned.id().unwrap());
        assert!(tracked.identity.is_some());
        let mut reader = BufReader::new(owned.stdout.take().unwrap());
        let mut line = String::new();
        tokio::time::timeout(Duration::from_secs(5), reader.read_line(&mut line)).await.unwrap().unwrap();
        let grandchild: u32 = line.trim().parse().unwrap();
        assert_eq!(read_identity(grandchild).unwrap().group, tracked.pid);
        let mut unrelated = Command::new("sleep").arg("60").kill_on_drop(true).spawn().unwrap();
        let unowned = TrackedProcess::capture(unrelated.id().unwrap());
        assert!(unowned.identity.is_none());
        assert!(kill_tracked(unowned).await.is_err());
        assert!(unrelated.try_wait().unwrap().is_none());
        kill_tracked(tracked).await.unwrap();
        let result = tokio::time::timeout(Duration::from_secs(5), owned.wait()).await.unwrap().unwrap();
        assert!(!result.success());
        let stopped = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let state = std::fs::read_to_string(format!("/proc/{grandchild}/stat"))
                    .ok().and_then(|stat| stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().next()).map(str::to_owned));
                if state.is_none() || state.as_deref() == Some("Z") {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }).await;
        assert!(stopped.is_ok());
        assert!(unrelated.try_wait().unwrap().is_none());
        unrelated.kill().await.unwrap();
    }

    #[tokio::test]
    async fn linux_generation_uses_script_and_cwd_with_spaces() {
        let root = std::env::temp_dir().join(format!("simpleugs-script test-{}", std::process::id()));
        let engine = root.join("UnrealEngine");
        std::fs::create_dir_all(&engine).unwrap();
        let script = project_script(&root);
        std::fs::write(&script, b"pwd\nexit 7\n").unwrap();
        let output = project_command(&script).current_dir(&engine).output().await.unwrap();
        assert_eq!(output.status.code(), Some(7));
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), engine.to_string_lossy());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn invalid_pid_is_never_signalled() {
        kill_tracked(TrackedProcess::capture(0)).await.unwrap();
        kill_tracked(TrackedProcess::capture(1)).await.unwrap();
        kill_tracked(TrackedProcess::capture(std::process::id())).await.unwrap();
    }
}
