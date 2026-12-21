// SPDX-FileCopyrightText: 2026 Clanto Services srls <info@clanto.it>
// SPDX-License-Identifier: AGPL-3.0-only OR Apache-2.0

//! PIN di sblocco delle impostazioni verificato dal servizio (CLANTO.md, «Irrigidimenti»).
//!
//! Upstream l'interfaccia legge il PIN via IPC e lo confronta in Dart: un utente della sessione
//! lo legge senza conoscerlo. Qui il servizio risponde a `unlock-pin` solo con `MARKER` (PIN
//! impostato) o vuoto, e verifica il PIN proposto (`clanto-unlock-pin-check`) con un limite ai
//! tentativi. Su Windows il `SyncConfig` verso peer non privilegiati non lo porta.

use hbb_common::{config::Config, log};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

/// Al posto del PIN: segnala che è impostato. Non digitabile, non è mai un PIN valido.
pub const MARKER: &str = "\u{2063}clanto-pin-set\u{2063}";
pub const IPC_CHECK: &str = "clanto-unlock-pin-check";
const MAX_FAILURES: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(60);

/// Tentativi sbagliati di fila, fine del blocco, blocchi già scattati (ognuno raddoppia, fino a
/// un'ora): un PIN di 4 cifre non si prova tutto in un giorno.
static FAILURES: Mutex<(u32, Option<Instant>, u32)> = Mutex::new((0, None, 0));

pub fn is_marker(value: &str) -> bool {
    value == MARKER
}

/// Ciò che esce dal servizio al posto del PIN.
pub fn masked(pin: String) -> String {
    if pin.is_empty() {
        pin
    } else {
        MARKER.to_owned()
    }
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn check_against(stored: &str, proposed: &str, now: Instant) -> bool {
    let mut failures = FAILURES.lock().unwrap_or_else(|e| e.into_inner());
    if failures.1.is_some_and(|until| now < until) {
        return false;
    }
    if !stored.is_empty() && same(stored, proposed) {
        *failures = (0, None, 0);
        return true;
    }
    failures.0 += 1;
    if failures.0 >= MAX_FAILURES {
        let lockout = LOCKOUT * 2u32.pow(failures.2.min(6)).min(60);
        *failures = (0, Some(now + lockout), failures.2 + 1);
        log::warn!("unlock PIN: too many wrong attempts, locked for {}s", lockout.as_secs());
    }
    false
}

/// Lato servizio: `Some(esito)` per la verifica del PIN, `None` se il nome non è nostro.
pub fn on_ipc_set(name: &str, proposed: &str) -> Option<bool> {
    (name == IPC_CHECK).then(|| check_against(&Config::get_unlock_pin(), proposed, Instant::now()))
}

/// `Config2` senza il PIN, per i peer IPC che non devono leggerlo.
pub fn without_pin(config2: hbb_common::config::Config2) -> hbb_common::config::Config2 {
    let Ok(mut value) = serde_json::to_value(&config2) else {
        return Default::default();
    };
    if let Some(map) = value.as_object_mut() {
        map.remove("unlock_pin");
    }
    serde_json::from_value(value).unwrap_or_default()
}

/// Lato UI desktop: chiede al servizio se `pin` è giusto. Senza servizio (portable) confronta
/// con la configurazione locale, con lo stesso limite ai tentativi.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn check(pin: String) -> bool {
    match send(pin.clone()) {
        Ok(ok) => ok,
        Err(err) => {
            log::warn!("unlock PIN check via service failed, checking locally: {err}");
            check_against(&Config::get_unlock_pin(), &pin, Instant::now())
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn send(pin: String) -> hbb_common::ResultType<bool> {
    use crate::ipc::Data;
    let runtime = hbb_common::tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let mut c = crate::ipc::connect(1000, "").await?;
        c.send(&Data::Config((IPC_CHECK.to_owned(), Some(pin)))).await?;
        if let Some(Data::Config((reply, Some(v)))) = c.next_timeout(1000).await? {
            if reply == IPC_CHECK {
                return Ok(v == "Y");
            }
        }
        hbb_common::bail!("no reply from the service")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_is_never_returned_and_wrong_attempts_lock() {
        assert_eq!(masked(String::new()), "");
        assert_eq!(masked("1234".to_owned()), MARKER);
        let now = Instant::now();
        assert!(check_against("1234", "1234", now));
        assert!(!check_against("", "", now), "nessun PIN impostato");
        for _ in 1..MAX_FAILURES {
            assert!(!check_against("1234", "0000", now));
        }
        assert!(!check_against("1234", "1234", now), "bloccato dopo i tentativi sbagliati");
        assert!(check_against("1234", "1234", now + LOCKOUT));
        assert!(!check_against("1234", MARKER, now + LOCKOUT));
    }

    #[test]
    fn config2_for_unprivileged_peers_drops_the_pin() {
        let config2: hbb_common::config::Config2 =
            serde_json::from_value(serde_json::json!({"unlock_pin": "1234"})).unwrap();
        assert!(serde_json::to_string(&config2).unwrap().contains("1234"));
        assert!(!serde_json::to_string(&without_pin(config2)).unwrap().contains("1234"));
    }
}
