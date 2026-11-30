//! Installing the local CA in the Windows certificate store so that Sage (which may validate the server
//! certificate) accepts the local SMTP server. Uses the system `certutil` tool; no code runs with extra privileges
//! except the single `certutil -addstore` call, which the user approves (UAC prompt for the machine store).

use std::path::Path;

pub const CA_SUBJECT: &str = "MailBridge local CA";

/// Where to install: the current user's store (no admin needed) or the whole machine (UAC prompt).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    CurrentUser,
    LocalMachine,
}

#[cfg(windows)]
fn certutil(args: &[&str]) -> Result<std::process::Output, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("certutil").args(args).creation_flags(CREATE_NO_WINDOW).output().map_err(|e| format!("certutil: {e}"))
}

/// True if a certificate named `CA_SUBJECT` is in the Root store of the given scope.
#[cfg(windows)]
pub fn is_installed(scope: Scope) -> bool {
    let mut args = vec![];
    if scope == Scope::CurrentUser {
        args.push("-user");
    }
    args.extend(["-store", "Root", CA_SUBJECT]);
    certutil(&args).map(|o| o.status.success()).unwrap_or(false)
}

#[cfg(windows)]
pub fn install(ca_path: &Path, scope: Scope) -> Result<(), String> {
    let path = ca_path.to_str().ok_or("invalid certificate path")?;
    match scope {
        Scope::CurrentUser => {
            let out = certutil(&["-user", "-addstore", "Root", path])?;
            if out.status.success() { Ok(()) } else { Err(format!("certutil failed: {}", String::from_utf8_lossy(&out.stdout).lines().last().unwrap_or(""))) }
        }
        Scope::LocalMachine => {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            // Elevated through UAC; the path is passed as an argument, never interpolated into a script.
            let script = "Start-Process -FilePath certutil -ArgumentList @('-addstore','Root',$args[0]) -Verb RunAs -Wait";
            let status = std::process::Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", script, path])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| e.to_string())?;
            if !status.success() {
                return Err("the elevated installation was cancelled or failed".into());
            }
            if is_installed(Scope::LocalMachine) { Ok(()) } else { Err("the certificate is not in the machine store (elevation refused?)".into()) }
        }
    }
}

#[cfg(not(windows))]
pub fn is_installed(_: Scope) -> bool {
    false
}

#[cfg(not(windows))]
pub fn install(_: &Path, _: Scope) -> Result<(), String> {
    Err("installing the certificate in the system store is only supported on Windows".into())
}
