// SPDX-FileCopyrightText: 2026 Clanto Services srls <info@clanto.it>
// SPDX-License-Identifier: AGPL-3.0-only OR Apache-2.0

//! Firma dei pacchetti Linux per l'aggiornamento dal servizio (CLANTO.md, «Aggiornamenti»).
//!
//! `.deb` e `.rpm` non portano una firma verificata da `dpkg`/`rpm` nel nostro flusso: la CI
//! pubblica accanto a ognuno `<pacchetto>.sig`, firma Ed25519 in base64 di
//! `clanto-release-v1\n<nome file>\n<SHA-256 del file>`, con la chiave di release Clanto
//! (dedicata, non la radice dei tenant). La pubblica è fissata al build in `CLANTO_RELEASE_KEY`;
//! senza (sviluppo) non si verifica nulla.

use hbb_common::{
    bail,
    sodiumoxide::crypto::{hash::sha256, sign},
    ResultType,
};

const CONTEXT: &[u8] = b"clanto-release-v1\n";

fn release_key() -> Option<&'static str> {
    option_env!("CLANTO_RELEASE_KEY").filter(|v| !v.is_empty())
}

fn message(file_name: &str, data: &[u8]) -> Vec<u8> {
    let mut msg = CONTEXT.to_vec();
    msg.extend_from_slice(file_name.as_bytes());
    msg.push(b'\n');
    msg.extend_from_slice(&sha256::hash(data).0);
    msg
}

fn verify_with(key_b64: &str, file_name: &str, data: &[u8], sig_b64: &str) -> bool {
    let Some(pk) = crate::decode64(key_b64).ok().and_then(|k| sign::PublicKey::from_slice(&k)) else {
        return false;
    };
    let Some(sig) = crate::decode64(sig_b64.trim())
        .ok()
        .and_then(|s| sign::Signature::from_bytes(&s).ok())
    else {
        return false;
    };
    sign::verify_detached(&sig, &message(file_name, data), &pk)
}

/// Scarica `<url>.sig` e verifica il pacchetto già scaricato da `url`.
pub fn check(client: &reqwest::blocking::Client, url: &str, file_name: &str, data: &[u8]) -> ResultType<()> {
    let Some(key) = release_key() else {
        hbb_common::log::warn!("no release key at build: {file_name} not signature-checked");
        return Ok(());
    };
    let sig_url = format!("{url}.sig");
    if crate::updater::get_update_download_file_from_url(&sig_url).is_none() {
        bail!("signature URL not allowed: {sig_url}");
    }
    let response = client.get(&sig_url).send()?;
    if !response.status().is_success() {
        bail!("signature download failed: {}", response.status());
    }
    let sig = response.text()?;
    if sig.len() > 1024 || !verify_with(key, file_name, data, &sig) {
        bail!("{file_name}: invalid release signature");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_signed_package_name_and_content_verify() {
        let (pk, sk) = sign::gen_keypair();
        let key = crate::encode64(pk.0);
        let name = "clantodesk-1.5.5-x86_64.deb";
        let sig = crate::encode64(sign::sign_detached(&message(name, b"pkg"), &sk).to_bytes());
        assert!(verify_with(&key, name, b"pkg", &sig));
        assert!(!verify_with(&key, name, b"other", &sig));
        assert!(!verify_with(&key, "clantodesk-1.5.4-x86_64.deb", b"pkg", &sig));
        let (other, _) = sign::gen_keypair();
        assert!(!verify_with(&crate::encode64(other.0), name, b"pkg", &sig));
        assert!(!verify_with(&key, name, b"pkg", "not base64"));
    }

    /// Firma prodotta da `.github/scripts/sign-linux-packages.sh` (OpenSSL) con una chiave di prova.
    #[test]
    fn ci_signature_verifies() {
        let key = "7X7YJpV3p2QDwFZRqdt4lo86nsuR4fBXNrze7Q2pmiA=";
        let sig = "VyDCg/lD2M4JQbKsEZ+6jg32P+/ebNIOxt4M1X3l+ppNKFt+sIuBN4//d85wAxx9q1LxqEcHZLUv6SU34yZFCA==";
        assert!(verify_with(key, "clantodesk-1.5.5-x86_64.deb", b"pkg", sig));
    }
}
