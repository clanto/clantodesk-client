// SPDX-FileCopyrightText: 2026 Clanto Services srls <info@clanto.it>
// SPDX-License-Identifier: AGPL-3.0-only OR Apache-2.0

//! Servizio di terminale legato al controller che l'ha aperto (CLANTO.md, «Irrigidimenti»).
//!
//! Upstream il `service_id` mandato dal controller basta per riprendere le shell di un servizio
//! persistente. Qui il servizio appartiene al controller che lo ha aperto: l'ID e, se il login
//! è firmato con la chiave del dispositivo, anche la chiave. Un `service_id` di un altro
//! proprietario non si riprende: si apre un servizio nuovo.

use crate::server::terminal_service;
use std::{collections::HashMap, sync::Mutex};

static OWNERS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// Proprietario di questa connessione: l'ID, più la chiave se la firma del login è valida.
pub fn owner_of(challenge: &str, controller_id: &str, key: &[u8], signature: &[u8]) -> String {
    let signed = !key.is_empty()
        && crate::clanto::trusted_controllers::verify_pinned_login(
            challenge,
            controller_id,
            key,
            key,
            signature,
        );
    if signed {
        format!("{controller_id}\n{}", crate::encode64(key))
    } else {
        controller_id.to_owned()
    }
}

/// `service_id` da usare: quello chiesto se libero o già di `owner`, altrimenti uno nuovo.
pub fn bind(requested: String, owner: &str) -> String {
    bind_with(requested, owner, &|id| {
        terminal_service::is_service_specified_user(id).is_some()
    })
}

fn bind_with(requested: String, owner: &str, exists: &dyn Fn(&str) -> bool) -> String {
    let mut guard = OWNERS.lock().unwrap_or_else(|e| e.into_inner());
    let owners = guard.get_or_insert_with(HashMap::new);
    owners.retain(|id, _| exists(id));
    let id = match owners.get(&requested) {
        Some(current) if current != owner => {
            hbb_common::log::warn!("terminal service of another controller requested, opening a new one");
            terminal_service::generate_service_id()
        }
        _ if requested.is_empty() => terminal_service::generate_service_id(),
        _ => requested,
    };
    owners.insert(id.clone(), owner.to_owned());
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_of_another_controller_is_not_resumed() {
        let live = |_: &str| true;
        let a = bind_with(String::new(), "111", &live);
        assert!(!a.is_empty());
        assert_eq!(bind_with(a.clone(), "111", &live), a, "lo stesso controller riprende");
        let b = bind_with(a.clone(), "222", &live);
        assert_ne!(b, a, "un altro controller apre un servizio nuovo");
        assert_ne!(bind_with(a.clone(), "111\nchiave", &live), a, "stesso ID, altra chiave");
        let gone = |id: &str| id != a;
        assert_ne!(bind_with(String::new(), "333", &gone), a);
    }
}
