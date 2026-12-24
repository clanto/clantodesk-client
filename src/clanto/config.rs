// SPDX-FileCopyrightText: 2026 Clanto Services srls <info@clanto.it>
// SPDX-License-Identifier: AGPL-3.0-only OR Apache-2.0

//! Branding e configurazione obbligatoria dell'infrastruttura ClantoDesk.

use super::{
    host_watermark::OPTION_HOST_WATERMARK,
    outgoing::{self, OPT_CLIPBOARD, OPT_FILE_TRANSFER},
    posture::{OPT_POSTURE_BYPASS, OPT_REQUIRE_PROTECTED_DEVICE},
    session_log::OPT_SESSION_LOG_DAYS,
};
use base::config::keys;
use hbb_common::{
    config::{self, Config},
    log,
};

/// WebRTC resta spento finche' `ice-servers` non punta a STUN/TURN Clanto.
pub fn webrtc_allowed() -> bool {
    false
}

/// Un controller non puo' chiedere di essere esentato dal 2FA ("Trust this
/// device"): l'host lo salverebbe fidandosi di hwid, ID e nome dichiarati dal
/// controller stesso. Con `false` il controller non mostra la casella e non
/// invia l'hwid; l'host ha `enable-trusted-devices` fissato a `N`.
pub fn controller_device_trust_allowed() -> bool {
    false
}

/// Nessun probe verso STUN pubblici: manderebbe l'IP del dispositivo a terzi.
/// Il probe IPv6 tornerà con uno STUN Clanto.
pub fn public_stun_allowed() -> bool {
    false
}

/// Predefiniti dei dispositivi nuovi (chiavi di `KEYS_DISPLAY_SETTINGS`).
/// Finiscono in `DEFAULT_DISPLAY_SETTINGS`, non in OVERWRITE: la preferenza
/// salvata dall'utente in `_default` vince, i peer gia' salvati non cambiano.
const NEW_PEER_DEFAULTS: [(&str, &str); 5] = [
    (keys::OPTION_VIEW_STYLE, "adaptive"),
    (keys::OPTION_DISABLE_CLIPBOARD, "Y"),
    (keys::OPTION_ENABLE_FILE_COPY_PASTE, "N"),
    (keys::OPTION_SHOW_REMOTE_CURSOR, "Y"),
    (keys::OPTION_DISABLE_AUDIO, "Y"),
];

fn apply_new_peer_defaults() {
    let mut defaults = config::DEFAULT_DISPLAY_SETTINGS.write().unwrap();
    for (k, v) in NEW_PEER_DEFAULTS {
        defaults.insert(k.to_owned(), v.to_owned());
    }
}

/// Predefiniti lato PC controllato (chiavi di `KEYS_SETTINGS`), in
/// `DEFAULT_SETTINGS`: un valore salvato dall'utente vince. Il timeout e' in minuti.
const HOST_DEFAULTS: [(&str, &str); 11] = [
    (keys::OPTION_ALLOW_AUTO_DISCONNECT, "Y"),
    (keys::OPTION_AUTO_DISCONNECT_TIMEOUT, "10"),
    (keys::OPTION_ENABLE_LAN_DISCOVERY, "N"),
    (keys::OPTION_ENABLE_TUNNEL, "N"),
    (keys::OPTION_ENABLE_REMOTE_RESTART, "N"),
    (keys::OPTION_ENABLE_TERMINAL, "N"),
    (keys::OPTION_ENABLE_CAMERA, "N"),
    (OPT_REQUIRE_PROTECTED_DEVICE, "N"),
    (OPT_POSTURE_BYPASS, ""),
    (OPT_SESSION_LOG_DAYS, "180"),
    (OPTION_HOST_WATERMARK, "N"),
];

fn apply_host_defaults() {
    let mut defaults = config::DEFAULT_SETTINGS.write().unwrap();
    for (k, v) in HOST_DEFAULTS {
        defaults.insert(k.to_owned(), v.to_owned());
    }
}

/// Applica branding e valori server iniettati al build prima che `Config`
/// venga usata per calcolare percorsi o impostazioni predefinite.
pub fn apply_build_config() {
    *config::APP_NAME.write().unwrap() = "ClantoDesk".to_owned();
    super::keystore::init();
    apply_new_peer_defaults();
    apply_host_defaults();

    // ClantoDesk usa un'infrastruttura gestita: l'account cloud non e' ancora
    // disponibile e i parametri dei server non devono essere modificabili
    // dall'interfaccia. Queste opzioni sono rispettate sia da Flutter mobile
    // sia dal client desktop.
    config::HARD_SETTINGS
        .write()
        .unwrap()
        .insert("disable-account".to_owned(), "Y".to_owned());
    config::BUILTIN_SETTINGS
        .write()
        .unwrap()
        .insert("hide-server-settings".to_owned(), "Y".to_owned());

    // enable-webrtc e' LocalConfig: fissarlo qui lo rende non modificabile dalla UI.
    if !webrtc_allowed() {
        config::OVERWRITE_LOCAL_SETTINGS
            .write()
            .unwrap()
            .insert("enable-webrtc".to_owned(), "N".to_owned());
    }

    // ORG e' dichiarato solo su macOS. Entra sia nel percorso di configurazione
    // sia nei nomi dei plist di servizio generati dai template upstream.
    #[cfg(target_os = "macos")]
    {
        *config::ORG.write().unwrap() = "it.clanto".to_owned();
    }

    if let Some(server) = option_env!("RENDEZVOUS_SERVER").filter(|v| !v.is_empty()) {
        *config::PROD_RENDEZVOUS_SERVER.write().unwrap() = server.to_owned();
        config::OVERWRITE_SETTINGS
            .write()
            .unwrap()
            .insert("custom-rendezvous-server".to_owned(), server.to_owned());
    }
    if let Some(key) = option_env!("RS_PUB_KEY").filter(|v| !v.is_empty()) {
        config::OVERWRITE_SETTINGS
            .write()
            .unwrap()
            .insert("key".to_owned(), key.to_owned());
    }
    if let Some(server) = option_env!("API_SERVER").filter(|v| !v.is_empty()) {
        config::OVERWRITE_SETTINGS
            .write()
            .unwrap()
            .insert("api-server".to_owned(), server.to_owned());
    }
    // Il relay va bloccato anche quando non e' fissato in build: la chiave
    // presente in OVERWRITE_SETTINGS rende impossibile scriverla e cancella un
    // valore gia' salvato. Vuota significa "quello annunciato dal rendezvous".
    config::OVERWRITE_SETTINGS.write().unwrap().insert(
        "relay-server".to_owned(),
        option_env!("RELAY_SERVER").unwrap_or("").to_owned(),
    );
    // Lato host del blocco "Trust this device": nessuna esenzione dal 2FA viene
    // salvata ne' consultata, e i dispositivi gia' salvati restano inerti.
    config::OVERWRITE_SETTINGS.write().unwrap().insert(
        keys::OPTION_ENABLE_TRUSTED_DEVICES.to_owned(),
        "N".to_owned(),
    );
    super::gpo::apply();
    apply_outgoing_restrictions();

    // Ruolo della build, fissato alla compilazione e non modificabile a runtime.
    // "outgoing" toglie il lato controllato: `RendezvousMediator::start_all` non
    // registra il dispositivo, quindi non ha un ID raggiungibile. "incoming"
    // toglie il lato client. Assente = entrambi.
    //
    // INVARIANTE DEL FORK: questa riga deve restare qui. Spostarla in una
    // sostituzione del workflow la rende invisibile a chi riporta le modifiche
    // upstream, e una sostituzione mancata produce in silenzio la variante
    // permissiva. Vedi CLANTO.md.
    if let Some(role) = option_env!("CONN_TYPE").filter(|v| !v.is_empty()) {
        match role {
            "outgoing" | "incoming" => {
                config::HARD_SETTINGS
                    .write()
                    .unwrap()
                    .insert("conn-type".to_owned(), role.to_owned());
                log::info!("build role: conn-type={}", role);
            }
            other => {
                // Un valore non riconosciuto non deve degradare in "tutto
                // permesso": e' un errore di build, non una preferenza.
                panic!(
                    "CONN_TYPE non valido: '{}'. Valori ammessi: outgoing, incoming.",
                    other
                );
            }
        }
    }
}

/// Ricalcolata anche quando cambia un'opzione `clanto-outgoing-*`
/// (`ui_interface::set_option`): riabilitarla toglie il blocco senza riavvio.
pub fn apply_outgoing_restrictions() {
    let mut overwrite = config::OVERWRITE_DISPLAY_SETTINGS.write().unwrap();
    for (option, key, value) in [
        (OPT_CLIPBOARD, keys::OPTION_DISABLE_CLIPBOARD, "Y"),
        (OPT_FILE_TRANSFER, keys::OPTION_ENABLE_FILE_COPY_PASTE, "N"),
    ] {
        if outgoing::allowed(option) {
            overwrite.remove(key);
        } else {
            overwrite.insert(key.to_owned(), value.to_owned());
        }
    }
}

/// Vero se rendezvous server e chiave sono fissati al build. In quel caso nome
/// dell'eseguibile e `custom.txt` non possono sostituirli.
pub fn servers_fixed_at_build() -> bool {
    servers_fixed(option_env!("RENDEZVOUS_SERVER"), option_env!("RS_PUB_KEY"))
}

/// Con i server fissati al build un ID `id@server?key=...`, anche da un link
/// `clantodesk://`, porterebbe il controller su un rendezvous e una chiave scelti
/// da chi ha scritto l'ID: si tiene solo l'ID.
pub fn drop_foreign_server(id: String) -> String {
    drop_foreign_server_if(servers_fixed_at_build(), id)
}

fn drop_foreign_server_if(fixed: bool, id: String) -> String {
    match id.split_once('@') {
        Some((raw_id, _)) if fixed => {
            log::warn!("Ignoring the server in peer ID {raw_id}: servers are fixed at build");
            raw_id.to_owned()
        }
        _ => id,
    }
}

/// Il socket UDP verso il rendezvous non è connesso: un datagramma da un'altra
/// sorgente non deve valere come risposta del server (permessi, IP del peer,
/// cambio ID). Con un proxy SOCKS il target può essere un nome e la sorgente
/// la riporta il proxy: lì il confronto non si può fare.
pub fn from_rendezvous(
    server: &hbb_common::TargetAddr<'_>,
    from: &hbb_common::TargetAddr<'_>,
) -> bool {
    use hbb_common::TargetAddr::Ip;
    match (server, from) {
        (Ip(server), Ip(from)) => {
            canonical_ip(server.ip()) == canonical_ip(from.ip()) && server.port() == from.port()
        }
        _ => true,
    }
}

/// `IpAddr::to_canonical`, che la nightly del build Windows a 32 bit (2023-10-13) non ha ancora
/// tra le API stabili.
fn canonical_ip(ip: std::net::IpAddr) -> std::net::IpAddr {
    match ip {
        std::net::IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, std::net::IpAddr::V4),
        ip => ip,
    }
}

/// Avatar del controller mostrato nella finestra di gestione. Un URL qualsiasi
/// lo scaricherebbe l'host prima del login, verso un indirizzo scelto dal peer
/// (anche nella LAN dell'host): si tengono le immagini inline e gli URL HTTPS
/// dell'api-server configurato su questo PC.
pub fn peer_avatar(avatar: &str) -> String {
    peer_avatar_for(avatar, super::enrollment::configured_api().as_deref())
}

fn peer_avatar_for(avatar: &str, api: Option<&str>) -> String {
    let avatar = avatar.trim();
    if avatar.starts_with("data:image/") {
        return avatar.to_owned();
    }
    let same_api = |api: &str| match (url::Url::parse(avatar), url::Url::parse(api)) {
        (Ok(avatar), Ok(api)) => avatar.scheme() == "https" && avatar.origin() == api.origin(),
        _ => false,
    };
    match api {
        Some(api) if same_api(api) => avatar.to_owned(),
        _ => String::new(),
    }
}

/// Forme del cursore tenute dal controller per l'interfaccia (upstream: nessun tetto). L'id lo
/// sceglie l'host: oltre il tetto la cache riparte da vuota e le forme si richiedono di nuovo.
pub const MAX_CURSOR_SHAPES: usize = 512;

pub fn trim_cursor_shapes<V>(shapes: &mut std::collections::HashMap<u64, V>, id: u64) {
    if shapes.len() >= MAX_CURSOR_SHAPES && !shapes.contains_key(&id) {
        shapes.clear();
    }
}

/// Terminali aperti al più in un servizio di terminale (upstream: nessun tetto). Ognuno è una
/// shell con un buffer di 1 MB: un controller non può aprirne senza limite.
pub const MAX_TERMINALS_PER_SERVICE: usize = 16;

/// Risposta di errore se il servizio ha già `MAX_TERMINALS_PER_SERVICE` terminali.
pub fn terminal_limit_response(open: usize) -> Option<base::message_proto::TerminalResponse> {
    use base::message_proto::{TerminalError, TerminalResponse};
    if open < MAX_TERMINALS_PER_SERVICE {
        return None;
    }
    let mut response = TerminalResponse::new();
    response.set_error(TerminalError {
        message: format!("Maximum number of terminals ({MAX_TERMINALS_PER_SERVICE}) reached"),
        ..Default::default()
    });
    Some(response)
}

/// `challenge` del messaggio `Hash` (upstream: 6 caratteri, 30 bit). È l'anti-replay delle
/// firme Clanto nel login (controller fidati, profili per ID, grant, postura): 32 caratteri
/// dello stesso alfabeto, 160 bit. Il controller la usa così com'è, di qualunque lunghezza.
pub fn login_challenge() -> String {
    Config::get_auto_password(32)
}

/// Messaggio più grande che il controller accetta dall'host (upstream: 1 GiB). Copre frame,
/// blocchi di file e appunti con immagini; oltre, un host malevolo esaurirebbe la memoria.
pub const MAX_CONTROLLER_MESSAGE: usize = 256 * 1024 * 1024;

/// Lo scambio di ruoli fa partire su questo PC una connessione verso l'ID che
/// il controller ha dichiarato: serve almeno il controllo della tastiera (niente
/// sola visione, né profilo `view`) e un ID senza server esterno.
/// Upstream verifica le credenziali di sistema del terminale prima della password
/// o del clic: chiunque raggiunga l'host potrebbe provarle. Nel fork si verificano
/// solo dopo l'autorizzazione ClantoDesk.
pub const fn os_login_before_authorization() -> bool {
    false
}

pub fn switch_sides_allowed(keyboard: bool, peer_id: &str) -> bool {
    let allowed = keyboard && !peer_id.is_empty() && !peer_id.contains('@');
    if !allowed {
        log::warn!("Switch sides refused for peer {peer_id}: keyboard control is required");
    }
    allowed
}

/// Copia di `Config` per un processo non privilegiato (Windows): senza chiave
/// privata dell'host e senza l'hash della password permanente.
pub fn without_machine_secrets(config: hbb_common::config::Config) -> hbb_common::config::Config {
    let Ok(mut value) = serde_json::to_value(&config) else {
        return Default::default();
    };
    if let Some(map) = value.as_object_mut() {
        map.remove("key_pair");
        map.remove("password");
    }
    serde_json::from_value(value).unwrap_or_default()
}

pub(crate) fn host_of(server: &str) -> String {
    let server = server.trim();
    if let Some(rest) = server.strip_prefix('[') {
        return rest.split(']').next().unwrap_or_default().to_owned();
    }
    match server.split_once(':') {
        Some((host, port)) if !port.contains(':') => host.to_owned(),
        _ => server.to_owned(),
    }
}

/// Server di rendezvous in uso e se è uno di quelli fissati al build
/// (`official`): la barra di stato lo mostra come server Clanto.
pub fn server_status_json() -> String {
    let host = host_of(&Config::get_rendezvous_server());
    let official = is_build_server(servers_fixed_at_build(), option_env!("RENDEZVOUS_SERVER"), &host);
    serde_json::json!({ "host": host, "official": official }).to_string()
}

fn is_build_server(fixed: bool, build: Option<&str>, host: &str) -> bool {
    fixed
        && !host.is_empty()
        && build.map_or(false, |servers| {
            servers.split(',').any(|s| host_of(s).eq_ignore_ascii_case(host))
        })
}

fn servers_fixed(server: Option<&str>, key: Option<&str>) -> bool {
    [server, key]
        .iter()
        .all(|v| v.is_some_and(|v| !v.is_empty()))
}

/// Impedisce a una build ClantoDesk priva di configurazione di ricadere in
/// silenzio sui server e sulla chiave pubblica RustDesk.
///
/// Deve essere chiamata dopo il caricamento del custom client, che puo' fornire
/// a sua volta rendezvous server e chiave.
pub fn ensure_own_server_configured() -> bool {
    match check_own_server_configured() {
        Ok(()) => true,
        Err(e) => {
            log::error!("{}", e);
            eprintln!("{}", e);
            false
        }
    }
}

fn check_own_server_configured() -> Result<(), String> {
    let allow_public = option_env!("CLANTO_ALLOW_PUBLIC_SERVER").unwrap_or("") == "1";
    let mut problems = Vec::new();

    if crate::common::using_public_server() {
        problems.push("nessun rendezvous server configurato (RENDEZVOUS_SERVER)");
    }
    let key = Config::get_option("key");
    if key.is_empty() {
        problems.push("nessuna chiave pubblica configurata (RS_PUB_KEY)");
    } else if key == config::RS_PUB_KEY {
        problems.push("la chiave pubblica configurata e' quella pubblica di RustDesk");
    }
    if problems.is_empty() {
        return Ok(());
    }

    let detail = problems.join("; ");
    if allow_public {
        log::warn!(
            "ATTENZIONE: build di sviluppo, si ricade sull'infrastruttura pubblica RustDesk ({}). \
             Non distribuire questo binario.",
            detail
        );
        return Ok(());
    }

    Err(format!(
        "Avvio interrotto: configurazione server Clanto assente o non valida ({}). \
         Questo binario e' stato compilato senza i secret RENDEZVOUS_SERVER/RS_PUB_KEY \
         e ricadrebbe sui server pubblici RustDesk.",
        detail
    ))
}

#[cfg(test)]
mod tests {

    #[test]
    fn cursor_shape_cache_is_bounded() {
        let mut shapes = std::collections::HashMap::new();
        for id in 0..(super::MAX_CURSOR_SHAPES as u64 * 3) {
            super::trim_cursor_shapes(&mut shapes, id);
            shapes.insert(id, ());
        }
        assert!(shapes.len() <= super::MAX_CURSOR_SHAPES);
    }

    #[test]
    fn terminal_count_is_capped_per_service() {
        assert!(super::terminal_limit_response(super::MAX_TERMINALS_PER_SERVICE - 1).is_none());
        assert!(super::terminal_limit_response(super::MAX_TERMINALS_PER_SERVICE).is_some());
    }

    #[test]
    fn login_challenge_has_160_bits() {
        let a = super::login_challenge();
        assert_eq!(a.len(), 32);
        assert_ne!(a, super::login_challenge());
    }

    #[test]
    fn oversized_remote_frames_are_not_converted() {
        assert!(scrap::codec::decoded_size_allowed(7680, 4320));
        assert!(scrap::codec::decoded_size_allowed(16384, 2160));
        assert!(!scrap::codec::decoded_size_allowed(16384, 16384));
        assert!(!scrap::codec::decoded_size_allowed(20000, 100));
    }

    #[test]
    fn build_server_is_recognized_without_port() {
        assert_eq!(super::host_of("rs.example.com:21116"), "rs.example.com");
        assert_eq!(super::host_of("[::1]:21116"), "::1");
        assert!(super::is_build_server(true, Some("a.example.com,b.example.com"), "B.example.com"));
        assert!(!super::is_build_server(true, Some("a.example.com"), "evil.example.com"));
        assert!(!super::is_build_server(false, Some("a.example.com"), "a.example.com"));
    }

    #[test]
    fn machine_secrets_are_removed_for_unprivileged_peers() {
        let config: hbb_common::config::Config =
            serde_json::from_value(serde_json::json!({"id": "123", "password": "hash", "salt": "s"}))
                .unwrap();
        let value = serde_json::to_value(super::without_machine_secrets(config)).unwrap();
        assert_eq!(value["id"], "123");
        assert_eq!(value["salt"], "s");
        assert_eq!(value["password"], "");
    }

    #[test]
    fn switch_sides_needs_keyboard_and_a_plain_id() {
        assert!(super::switch_sides_allowed(true, "123456789"));
        assert!(!super::switch_sides_allowed(false, "123456789"));
        assert!(!super::switch_sides_allowed(true, "123@evil.example.com"));
        assert!(!super::switch_sides_allowed(true, ""));
    }

    #[test]
    fn peer_avatar_keeps_inline_images_and_the_own_api_server_only() {
        let api = Some("https://api.example.com");
        let inline = "data:image/png;base64,AAAA";
        assert_eq!(super::peer_avatar_for(inline, None), inline);
        let own = "https://api.example.com/avatar/1.png";
        assert_eq!(super::peer_avatar_for(own, api), own);
        assert_eq!(super::peer_avatar_for("http://192.168.1.1/admin", api), "");
        assert_eq!(super::peer_avatar_for("https://evil.example.com/a.png", api), "");
        assert_eq!(super::peer_avatar_for("http://api.example.com/a.png", api), "");
        assert_eq!(super::peer_avatar_for(own, None), "");
    }

    #[test]
    fn rendezvous_datagrams_only_from_the_server() {
        use hbb_common::TargetAddr;
        let server = TargetAddr::Ip("203.0.113.5:21116".parse().unwrap());
        let ip = |s: &str| TargetAddr::Ip(s.parse().unwrap());
        assert!(super::from_rendezvous(&server, &ip("203.0.113.5:21116")));
        assert!(super::from_rendezvous(&server, &ip("[::ffff:203.0.113.5]:21116")));
        assert!(!super::from_rendezvous(&server, &ip("198.51.100.7:21116")));
        assert!(!super::from_rendezvous(&server, &ip("203.0.113.5:40000")));
        let named = TargetAddr::Domain("rs.example.com".into(), 21116);
        assert!(super::from_rendezvous(&named, &ip("198.51.100.7:21116")));
    }

    #[test]
    fn foreign_server_in_peer_id_is_dropped_only_with_fixed_servers() {
        let id = "123456789@evil.example.com?key=AAAA".to_owned();
        assert_eq!(super::drop_foreign_server_if(true, id.clone()), "123456789");
        assert_eq!(super::drop_foreign_server_if(true, "123@public".to_owned()), "123");
        assert_eq!(super::drop_foreign_server_if(false, id.clone()), id);
        assert_eq!(super::drop_foreign_server_if(true, "123456789".to_owned()), "123456789");
    }
    use super::{
        apply_host_defaults, apply_new_peer_defaults, servers_fixed, OPTION_HOST_WATERMARK,
    };
    use base::config::keys;
    use hbb_common::config::UserDefaultConfig;

    #[test]
    fn fixed_only_when_server_and_key_are_set() {
        assert!(servers_fixed(Some("rs.example.org"), Some("pubkey")));
        assert!(!servers_fixed(None, None));
        assert!(!servers_fixed(Some("rs.example.org"), None));
        assert!(!servers_fixed(None, Some("pubkey")));
    }

    #[test]
    fn empty_values_do_not_count_as_set() {
        assert!(!servers_fixed(Some(""), Some("pubkey")));
        assert!(!servers_fixed(Some("rs.example.org"), Some("")));
        assert!(!servers_fixed(Some(""), Some("")));
    }

    #[test]
    fn new_peer_defaults_apply_when_user_has_no_preference() {
        apply_new_peer_defaults();
        let cfg = UserDefaultConfig::default();
        assert_eq!(cfg.get(keys::OPTION_VIEW_STYLE), "adaptive");
        assert_eq!(cfg.get(keys::OPTION_DISABLE_CLIPBOARD), "Y");
        assert_eq!(cfg.get(keys::OPTION_ENABLE_FILE_COPY_PASTE), "N");
        assert_eq!(cfg.get(keys::OPTION_SHOW_REMOTE_CURSOR), "Y");
        assert_eq!(cfg.get(keys::OPTION_DISABLE_AUDIO), "Y");
    }

    #[test]
    fn new_peer_defaults_are_not_locked() {
        apply_new_peer_defaults();
        let overwrite = hbb_common::config::OVERWRITE_DISPLAY_SETTINGS.read().unwrap();
        assert!(super::NEW_PEER_DEFAULTS
            .iter()
            .all(|(k, _)| !overwrite.contains_key(*k)));
    }

    #[test]
    fn host_defaults_are_defaults_not_overwrites() {
        apply_host_defaults();
        let defaults = hbb_common::config::DEFAULT_SETTINGS.read().unwrap();
        assert_eq!(defaults.get(keys::OPTION_AUTO_DISCONNECT_TIMEOUT).map(String::as_str), Some("10"));
        assert_eq!(defaults.get(keys::OPTION_ENABLE_TUNNEL).map(String::as_str), Some("N"));
        assert_eq!(
            defaults.get(OPTION_HOST_WATERMARK).map(String::as_str),
            Some("N")
        );
        let overwrite = hbb_common::config::OVERWRITE_SETTINGS.read().unwrap();
        assert!(super::HOST_DEFAULTS.iter().all(|(k, _)| !overwrite.contains_key(*k)));
    }
}
