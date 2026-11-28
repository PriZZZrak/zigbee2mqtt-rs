//! Boot-recovery hook installation and offline verification.
//!
//! `setsid` protects the running process from an SSH disconnect, but it does
//! not survive a reboot. This hook runs `hil-runner recover` during boot and
//! restores Node.js before an unattended HIL window is allowed.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::config::Config;

pub fn root_from_env() -> PathBuf {
    std::env::var_os("HIL_ROOT")
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub fn init_path(root: &Path) -> PathBuf {
    root.join("etc/init.d/hil-recover")
}

pub fn rc_path(root: &Path) -> PathBuf {
    root.join("etc/rc.d/S99hil-recover")
}

pub fn install(root: &Path, config: &Config, exe: &Path) -> Result<PathBuf, String> {
    let config_path = config.state_path();
    std::fs::create_dir_all(root.join("etc/init.d"))
        .map_err(|error| format!("create init.d: {error}"))?;
    std::fs::create_dir_all(root.join("etc/rc.d"))
        .map_err(|error| format!("create rc.d: {error}"))?;
    let script = format!(
        "#!/bin/sh /etc/rc.common\n\
         # Installed by hil-runner; restores Node.js after an interrupted HIL.\n\
         START=99\n\
         STOP=10\n\
         start() {{\n\
         \t[ -r {config} ] || exit 0\n\
         \t{exe} recover --config {config} >>/var/log/hil-recover.log 2>&1\n\
         }}\n",
        config = shell_quote(&config_path.display().to_string()),
        exe = shell_quote(&exe.display().to_string()),
    );
    let path = init_path(root);
    std::fs::write(&path, script).map_err(|error| format!("write init: {error}"))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .map_err(|error| format!("chmod init: {error}"))?;
    let rc = rc_path(root);
    let _ = std::fs::remove_file(&rc);
    std::os::unix::fs::symlink("../init.d/hil-recover", &rc)
        .map_err(|error| format!("enable init: {error}"))?;
    Ok(path)
}

pub fn check(root: &Path, config: &Config) -> Result<(), String> {
    let init = init_path(root);
    let metadata = std::fs::metadata(&init).map_err(|error| {
        format!(
            "boot recovery hook is missing ({}): {error}",
            init.display()
        )
    })?;
    if metadata.permissions().mode() & 0o111 == 0 {
        return Err(format!(
            "boot recovery hook is not executable: {}",
            init.display()
        ));
    }
    let text =
        std::fs::read_to_string(&init).map_err(|error| format!("read boot hook: {error}"))?;
    if !text.contains("recover --config") {
        return Err("boot hook does not invoke `hil-runner recover`".to_owned());
    }
    let rc = rc_path(root);
    if !rc.exists() {
        return Err(format!(
            "boot hook is not enabled: {} is missing",
            rc.display()
        ));
    }
    if !config.state_path().exists() {
        return Err(format!(
            "session state is missing: {}",
            config.state_path().display()
        ));
    }
    Ok(())
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}
