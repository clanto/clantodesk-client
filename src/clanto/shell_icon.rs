// SPDX-FileCopyrightText: 2026 Clanto Services srls <info@clanto.it>
// SPDX-License-Identifier: AGPL-3.0-only OR Apache-2.0

//! Icona sulla barra delle applicazioni dopo un'installazione.
//!
//! ClantoDesk e le build dei partner usano lo stesso percorso dell'eseguibile: passando
//! dall'una all'altra Explorer può tenere in cache l'icona vecchia o quella generica.
//! La notifica parte dall'interfaccia perché da SYSTEM (MSI, aggiornamento dal servizio)
//! non raggiunge l'Explorer dell'utente.

use hbb_common::config::LocalConfig;
use std::time::UNIX_EPOCH;

const LOCAL_OPT_ICON_REFRESHED: &str = "clanto-icon-refreshed";

/// Una volta per utente e per installazione, prima che si apra la finestra.
pub fn refresh_after_install() {
    if !crate::platform::is_cur_exe_the_installed() {
        return;
    }
    // nosemgrep: rust.lang.security.current-exe.current-exe -- solo per rileggere l'icona
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let created = std::fs::metadata(&exe)
        .and_then(|m| m.created())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let current = format!("{}|{}|{created}", super::brand::NAME, crate::VERSION);
    if LocalConfig::get_option(LOCAL_OPT_ICON_REFRESHED) == current {
        return;
    }
    clanto_win::shell::refresh_icons(&exe);
    LocalConfig::set_option(LOCAL_OPT_ICON_REFRESHED.to_owned(), current);
}
