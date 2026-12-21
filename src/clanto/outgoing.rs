// SPDX-FileCopyrightText: 2026 Clanto Services srls <info@clanto.it>
// SPDX-License-Identifier: AGPL-3.0-only OR Apache-2.0

//! Restrizioni applicate dal controller alle proprie sessioni in uscita.

use hbb_common::config::Config;

pub const OPT_FILE_TRANSFER: &str = "clanto-outgoing-file-transfer";
pub const OPT_CLIPBOARD: &str = "clanto-outgoing-clipboard";
pub const OPT_TUNNEL: &str = "clanto-outgoing-tunnel";
pub const OPT_TERMINAL: &str = "clanto-outgoing-terminal";
pub const OPT_REMOTE_PRINTER: &str = "clanto-outgoing-remote-printer";
pub const OPT_RECORD: &str = "clanto-outgoing-record";

pub fn allowed(key: &str) -> bool {
    allowed_value(&Config::get_option(key))
}

fn allowed_value(value: &str) -> bool {
    value != "N"
}

/// Richiesta dell'host di leggere i file negli appunti del controller. Upstream
/// ferma solo i messaggi iniziali quando il copia/incolla file è spento: queste
/// richieste vanno fermate anche loro, altrimenti un host le serve lo stesso.
#[cfg(any(target_os = "windows", feature = "unix-file-copy-paste"))]
pub fn is_file_data_request(clip: &clipboard::ClipboardFile) -> bool {
    matches!(
        clip,
        clipboard::ClipboardFile::FormatDataRequest { .. }
            | clipboard::ClipboardFile::FileContentsRequest { .. }
    )
}

/// Tetto di un job di stampa remota, tenuto in memoria dal controller.
pub const MAX_PRINT_JOB_BYTES: u64 = 256 * 1024 * 1024;

pub fn print_job_too_big(size: u64) -> bool {
    size > MAX_PRINT_JOB_BYTES
}

static SCREENSHOTS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Il controller ha chiesto uno screenshot per la sessione `sid`.
pub fn screenshot_requested(sid: &str) {
    if let Ok(mut pending) = SCREENSHOTS.lock() {
        if !pending.iter().any(|p| p == sid) {
            pending.push(sid.to_owned());
        }
    }
}

/// Vero una volta per richiesta: uno screenshot che l'host manda senza
/// richiesta non sostituisce quello in memoria né apre la finestra.
pub fn screenshot_expected(sid: &str) -> bool {
    let Ok(mut pending) = SCREENSHOTS.lock() else {
        return false;
    };
    let before = pending.len();
    pending.retain(|p| p != sid);
    pending.len() != before
}

#[cfg(test)]
mod tests {
    use super::allowed_value;

    #[test]
    fn screenshot_only_when_requested_and_once() {
        assert!(!super::screenshot_expected("s-test"));
        super::screenshot_requested("s-test");
        assert!(super::screenshot_expected("s-test"));
        assert!(!super::screenshot_expected("s-test"));
    }

    #[test]
    fn absent_or_yes_allows_and_no_blocks() {
        assert!(allowed_value(""));
        assert!(allowed_value("Y"));
        assert!(!allowed_value("N"));
    }

    #[cfg(any(target_os = "windows", feature = "unix-file-copy-paste"))]
    #[test]
    fn host_requests_for_controller_files_are_recognized() {
        use clipboard::ClipboardFile;
        assert!(super::is_file_data_request(&ClipboardFile::FormatDataRequest {
            requested_format_id: 1
        }));
        assert!(super::is_file_data_request(&ClipboardFile::FileContentsRequest {
            stream_id: 0,
            list_index: 0,
            dw_flags: 0,
            n_position_low: 0,
            n_position_high: 0,
            cb_requested: 0,
            have_clip_data_id: false,
            clip_data_id: 0,
        }));
        assert!(!super::is_file_data_request(&ClipboardFile::MonitorReady));
        assert!(!super::is_file_data_request(&ClipboardFile::FileContentsResponse {
            msg_flags: 0,
            stream_id: 0,
            requested_data: vec![],
        }));
    }
}
