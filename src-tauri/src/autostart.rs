use std::io::ErrorKind;

use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
use winreg::RegKey;

use crate::error::AppResult;

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APP_VALUE_NAME: &str = "SaveVault";

pub fn is_autostart_enabled() -> bool {
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_SUBKEY, KEY_READ)
    else {
        return false;
    };
    key.get_value::<String, _>(APP_VALUE_NAME)
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

pub fn set_autostart(enabled: bool, start_minimized: bool) -> AppResult<()> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_SUBKEY, KEY_READ | KEY_WRITE)?;

    if enabled {
        let exe_path = std::env::current_exe()?;
        let exe_str = exe_path.to_string_lossy();
        let command = if start_minimized {
            format!("\"{exe_str}\" --minimized")
        } else {
            format!("\"{exe_str}\"")
        };
        key.set_value(APP_VALUE_NAME, &command)?;
    } else if let Err(err) = key.delete_value(APP_VALUE_NAME) {
        if err.kind() != ErrorKind::NotFound {
            return Err(err.into());
        }
    }

    Ok(())
}
