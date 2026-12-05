//! Installation de l'autorité locale dans le magasin de certificats de Windows pour que Sage (qui peut vérifier le certificat du
//! serveur) accepte le serveur SMTP local. Utilise l'outil système `certutil` ; aucun code ne s'exécute avec des privilèges
//! supplémentaires, hormis l'unique appel `certutil -addstore`, que l'utilisateur approuve (invite UAC pour le magasin de l'ordinateur).

use std::path::Path;

/// Où installer : le magasin de l'utilisateur courant (sans droits d'administrateur) ou celui de tout l'ordinateur (invite UAC).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    CurrentUser,
    LocalMachine,
}

#[cfg(windows)]
fn certutil(args: &[&str]) -> Result<std::process::Output, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("certutil").args(args).creation_flags(CREATE_NO_WINDOW).output().map_err(|e| format!("certutil : {e}"))
}

/// Vrai si un certificat nommé `subject` est dans le magasin Racine de la portée indiquée.
#[cfg(windows)]
pub fn is_installed(scope: Scope, subject: &str) -> bool {
    let mut args = vec![];
    if scope == Scope::CurrentUser {
        args.push("-user");
    }
    args.extend(["-store", "Root", subject]);
    certutil(&args).map(|o| o.status.success()).unwrap_or(false)
}

#[cfg(windows)]
pub fn install(ca_path: &Path, subject: &str, scope: Scope) -> Result<(), String> {
    let path = ca_path.to_str().ok_or("chemin de certificat invalide")?;
    match scope {
        Scope::CurrentUser => {
            let out = certutil(&["-user", "-addstore", "Root", path])?;
            if out.status.success() { Ok(()) } else { Err(format!("certutil a échoué : {}", String::from_utf8_lossy(&out.stdout).lines().last().unwrap_or(""))) }
        }
        Scope::LocalMachine => {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            // Élévation par UAC ; le chemin est passé en argument, jamais inséré dans un script.
            let script = "Start-Process -FilePath certutil -ArgumentList @('-addstore','Root',$args[0]) -Verb RunAs -Wait";
            let status = std::process::Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", script, path])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| e.to_string())?;
            if !status.success() {
                return Err("l'installation avec élévation a été annulée ou a échoué".into());
            }
            if is_installed(Scope::LocalMachine, subject) { Ok(()) } else { Err("le certificat n'est pas dans le magasin de l'ordinateur (élévation refusée ?)".into()) }
        }
    }
}

#[cfg(not(windows))]
pub fn is_installed(_: Scope, _: &str) -> bool {
    false
}

#[cfg(not(windows))]
pub fn install(_: &Path, _: &str, _: Scope) -> Result<(), String> {
    Err("l'installation du certificat dans le magasin système n'est prise en charge que sous Windows".into())
}
