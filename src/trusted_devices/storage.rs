use hbb_common::{
    anyhow::anyhow,
    bail,
    config::Config2,
    password_security::{
        encrypt_scoped_payload, key_provider_registered, symmetric_crypt, symmetric_crypt_scoped,
        KeyScope, MACHINE_ENC_VERSION,
    },
    sodiumoxide::base64,
    ResultType,
};
use std::sync::{Mutex, MutexGuard};

const ENCRYPTION_VERSION: &str = "00";
static GRANTS_LOCK: Mutex<()> = Mutex::new(());

pub(super) struct GrantsStorage {
    _lock: MutexGuard<'static, ()>,
}

impl GrantsStorage {
    pub fn lock() -> ResultType<Self> {
        Ok(Self {
            _lock: GRANTS_LOCK
                .lock()
                .map_err(|_| anyhow!("Trusted-device storage lock is poisoned"))?,
        })
    }

    pub fn read(&self) -> ResultType<super::Grants> {
        let (value, legacy) = Config2::get_trusted_device_stores()?;
        let mut grants = match decode(&value) {
            Ok(grants) => grants,
            Err(error) => {
                const LOG_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);
                hbb_common::throttled_log!(
                    LOG_INTERVAL,
                    warn,
                    "Revoking unreadable trusted-device grants: {error}"
                );
                // An unreadable V2 scope cannot authorize a remaining legacy copy.
                Config2::set_trusted_devices_v2(String::new())?;
                return Ok(super::Grants::default());
            }
        };
        if !legacy.is_empty() {
            super::legacy::import(&mut grants, &legacy, value.is_empty())?;
            self.write(&grants)?;
        }
        Ok(grants)
    }

    pub fn exists(&self) -> ResultType<bool> {
        Ok(Config2::has_trusted_devices_v2()?
            || !Config2::get_trusted_device_stores()?.1.is_empty())
    }

    pub fn write(&self, grants: &super::Grants) -> ResultType<()> {
        let plaintext = serde_json::to_vec(grants)?;
        // Same rule as the other host secrets: the machine key when the Clanto key provider is
        // registered, the upstream format only without one, never "00" when the key is missing.
        let (version, ciphertext) = match encrypt_scoped_payload(&plaintext, KeyScope::Machine) {
            Ok(payload) => (MACHINE_ENC_VERSION, payload),
            Err(()) if key_provider_registered() => {
                bail!("machine credential key is unavailable")
            }
            Err(()) => (
                ENCRYPTION_VERSION,
                symmetric_crypt(&plaintext, true)
                    .map_err(|_| anyhow!("Could not encrypt trusted-device grants"))?,
            ),
        };
        Config2::set_trusted_devices_v2(format!(
            "{version}{}",
            base64::encode(&ciphertext, base64::Variant::Original)
        ))
    }
}

fn decode(value: &str) -> ResultType<super::Grants> {
    if value.is_empty() {
        return Ok(super::Grants::default());
    }
    let (scoped, ciphertext) = if let Some(rest) = value.strip_prefix(MACHINE_ENC_VERSION) {
        (true, rest)
    } else if let Some(rest) = value.strip_prefix(ENCRYPTION_VERSION) {
        (false, rest)
    } else {
        bail!("Invalid encrypted trusted-device grants");
    };
    let ciphertext = base64::decode(ciphertext, base64::Variant::Original)
        .map_err(|_| anyhow!("Invalid encrypted trusted-device grants"))?;
    let plaintext = if scoped {
        let mut data = MACHINE_ENC_VERSION.as_bytes().to_vec();
        data.extend(ciphertext);
        symmetric_crypt_scoped(&data, false, KeyScope::Machine)
    } else {
        symmetric_crypt(&ciphertext, false)
    }
    .map_err(|_| anyhow!("Could not decrypt trusted-device grants"))?;
    serde_json::from_slice(&plaintext).map_err(|_| anyhow!("Invalid trusted-device grants"))
}
