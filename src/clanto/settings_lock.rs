// SPDX-FileCopyrightText: 2026 Clanto Services srls <info@clanto.it>
// SPDX-License-Identifier: AGPL-3.0-only OR Apache-2.0

use hbb_common::config;

pub const OPT_LOCK_SETTINGS: &str = "clanto-lock-settings";
pub const MANAGED_SETTINGS_MESSAGE: &str = "Settings are managed by policy";
pub const LOCKED_LOCAL_FLUTTER_OPTIONS: &[&str] =
    &["clanto-local-password", "clanto-local-password-scope"];

pub fn user_write_allowed(lock_value: &str) -> bool {
    lock_value != "Y"
}

pub fn user_write_allowed_now() -> bool {
    let overwrite = config::OVERWRITE_SETTINGS.read().unwrap();
    user_write_allowed(
        overwrite
            .get(OPT_LOCK_SETTINGS)
            .map(String::as_str)
            .unwrap_or_default(),
    )
}

/// Scritture IPC sul canale principale che cambiano la configurazione senza
/// passare da `Data::Options` (il canale `_service` verifica già il mittente). Su Windows nessun mittente legittimo manda
/// `SyncConfig(Some)` al servizio; su Linux e macOS lo manda il servizio root.
/// `Some` se la scrittura va rifiutata, con l'eventuale risposta per chi la
/// aspetta (`SyncConfig`).
#[cfg(not(target_os = "ios"))]
pub fn ipc_write_refusal(
    data: &crate::ipc::Data,
    peer_root: bool,
) -> Option<Option<crate::ipc::Data>> {
    use crate::ipc::Data;
    let refusal = match data {
        Data::SyncConfig(Some(_)) if cfg!(windows) || !(peer_root || user_write_allowed_now()) => {
            Some(Some(Data::SecurityConfigError(MANAGED_SETTINGS_MESSAGE.to_owned())))
        }
        Data::Socks(Some(_)) if !user_write_allowed_now() => Some(None),
        Data::Config((name, Some(_))) if name == "salt" && !user_write_allowed_now() => {
            Some(Some(Data::SecurityConfigError(MANAGED_SETTINGS_MESSAGE.to_owned())))
        }
        _ => None,
    };
    if refusal.is_some() {
        hbb_common::log::warn!("IPC configuration write refused: {MANAGED_SETTINGS_MESSAGE}");
    }
    refusal
}

pub fn user_option_write_allowed(key: &str) -> bool {
    key != OPT_LOCK_SETTINGS && user_write_allowed_now()
}

pub fn user_local_flutter_option_write_allowed(key: &str, lock_value: &str) -> bool {
    !LOCKED_LOCAL_FLUTTER_OPTIONS.contains(&key) || user_write_allowed(lock_value)
}

pub fn user_local_flutter_option_write_allowed_now(key: &str) -> bool {
    let overwrite = config::OVERWRITE_SETTINGS.read().unwrap();
    user_local_flutter_option_write_allowed(
        key,
        overwrite
            .get(OPT_LOCK_SETTINGS)
            .map(String::as_str)
            .unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::{user_local_flutter_option_write_allowed, user_write_allowed};

    #[test]
    fn absent_or_disabled_policy_allows_user_writes() {
        assert!(user_write_allowed(""));
        assert!(user_write_allowed("N"));
    }

    #[test]
    fn enabled_policy_rejects_user_writes() {
        assert!(!user_write_allowed("Y"));
    }

    #[test]
    fn enabled_policy_only_rejects_protected_local_settings_password() {
        for lock_value in ["", "N", "Y"] {
            for key in ["access_token", "user_info", "theme", "lang"] {
                assert!(user_local_flutter_option_write_allowed(key, lock_value));
            }
        }
        assert!(!user_local_flutter_option_write_allowed(
            "clanto-local-password",
            "Y"
        ));
        assert!(!user_local_flutter_option_write_allowed(
            "clanto-local-password-scope",
            "Y"
        ));
        assert!(user_local_flutter_option_write_allowed(
            "clanto-local-password",
            "N"
        ));
    }
}
