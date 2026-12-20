use hbb_common::{
    anyhow::anyhow,
    bail,
    config::Config,
    get_time,
    password_security::{decrypt_vec_or_original_scoped, encrypt_vec_or_original_scoped, KeyScope},
    tls::TlsType,
    ResultType,
};
use serde_derive::{Deserialize, Serialize};
use std::{fmt, sync::Mutex, time::Duration};
use totp_rs::{Algorithm, Secret, TOTP};

lazy_static::lazy_static! {
    static ref CURRENT_2FA: Mutex<Option<(TOTPInfo, TOTP)>> = Mutex::new(None);
}

const TAG_LOGIN: &str = "Connection";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TOTPInfo {
    pub name: String,
    pub secret: Vec<u8>,
    pub digits: usize,
    pub created_at: i64,
}

impl TOTPInfo {
    fn new_totp(&self) -> ResultType<TOTP> {
        self.new_totp_with_app_name(&crate::get_app_name())
    }

    fn new_totp_with_app_name(&self, app_name: &str) -> ResultType<TOTP> {
        let totp = TOTP::new(
            Algorithm::SHA1,
            self.digits,
            1,
            30,
            self.secret.clone(),
            Some(format!("{} {}", app_name, TAG_LOGIN)),
            self.name.clone(),
        )?;
        Ok(totp)
    }

    fn gen_totp_info(name: String, digits: usize) -> ResultType<TOTPInfo> {
        let secret = Secret::generate_secret();
        let totp = TOTPInfo {
            secret: secret.to_bytes()?,
            name,
            digits,
            created_at: get_time(),
            ..Default::default()
        };
        Ok(totp)
    }

    pub fn into_string(&self) -> ResultType<String> {
        let secret =
            encrypt_vec_or_original_scoped(self.secret.as_slice(), KeyScope::Machine, 1024);
        if secret.is_empty() && !self.secret.is_empty() {
            bail!("machine credential key is unavailable")
        }
        let totp_info = TOTPInfo {
            secret,
            ..self.clone()
        };
        let s = serde_json::to_string(&totp_info)?;
        Ok(s)
    }

    pub fn from_str(data: &str) -> ResultType<TOTP> {
        Self::from_str_with_migration(data).map(|(_, totp, _)| totp)
    }

    fn from_str_with_migration(data: &str) -> ResultType<(TOTPInfo, TOTP, bool)> {
        let mut totp_info = serde_json::from_str::<TOTPInfo>(data)?;
        let (secret, success, store_again) =
            decrypt_vec_or_original_scoped(&totp_info.secret, KeyScope::Machine);
        if success {
            totp_info.secret = secret;
            let totp = totp_info.new_totp()?;
            return Ok((totp_info, totp, store_again));
        } else {
            bail!("decrypt_vec_or_original 2fa secret failed")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TOTPInfo;

    #[test]
    fn otpauth_uri_uses_runtime_app_name_without_changing_codes() {
        let info = TOTPInfo {
            name: "123456789".to_owned(),
            secret: vec![7; 20],
            digits: 6,
            created_at: 0,
        };
        let branded = info.new_totp_with_app_name("ClantoDesk").unwrap();
        let legacy = info.new_totp_with_app_name("RustDesk").unwrap();
        let uri = branded.get_url();
        let at = 1_700_000_000;

        assert_eq!(uri.matches("ClantoDesk%20Connection").count(), 2);
        assert!(!uri.contains("RustDesk"));
        assert!(branded.check(&legacy.generate(at), at));
    }
}

pub fn generate2fa() -> String {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let id = crate::ipc::get_id();
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let id = Config::get_id();
    if let Ok(info) = TOTPInfo::gen_totp_info(id, 6) {
        if let Ok(totp) = info.new_totp() {
            let code = totp.get_url();
            *CURRENT_2FA.lock().unwrap() = Some((info, totp));
            return code;
        }
    }
    "".to_owned()
}

pub fn verify2fa(code: String) -> bool {
    if let Some((info, totp)) = CURRENT_2FA.lock().unwrap().as_ref() {
        if let Ok(res) = totp.check_current(&code) {
            if res {
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                if let Ok(plain) = serde_json::to_string(info) {
                    return crate::clanto::two_factor_store::save(
                        crate::clanto::two_factor_store::IPC_2FA,
                        plain,
                    );
                }
                #[cfg(any(target_os = "android", target_os = "ios"))]
                if let Ok(v) = info.into_string() {
                    if let Err(error) = crate::ui_interface::set_auth_option("2fa".to_owned(), v) {
                        hbb_common::log::error!("2FA configuration update rejected: {error}");
                        return false;
                    }
                    return res;
                }
            }
        }
    }
    false
}

/// Cifra nel servizio un TOTPInfo ricevuto in chiaro dalla UI.
pub(crate) fn encrypt_plain_2fa(plain: &str) -> ResultType<String> {
    let info = serde_json::from_str::<TOTPInfo>(plain)?;
    if info.secret.is_empty() {
        bail!("empty 2fa secret");
    }
    info.new_totp()?;
    info.into_string()
}

/// TOTPInfo in chiaro da un valore cifrato con la chiave di questo processo.
pub(crate) fn plain_2fa(data: &str) -> Option<String> {
    let (info, _, _) = TOTPInfo::from_str_with_migration(data).ok()?;
    serde_json::to_string(&info).ok()
}

pub fn get_2fa(raw: Option<String>) -> Option<TOTP> {
    let stored_locally = raw.is_none();
    let data = raw.unwrap_or_else(|| Config::get_option("2fa"));
    TOTPInfo::from_str_with_migration(&data)
        .map(|(info, totp, store_again)| {
            if stored_locally && store_again {
                if let Ok(migrated) = info.into_string() {
                    Config::set_option("2fa".to_owned(), migrated);
                }
            }
            Some(totp)
        })
        .unwrap_or_default()
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct TelegramBot {
    #[serde(skip)]
    pub token_str: String,
    pub token: Vec<u8>,
    pub chat_id: String,
}

impl fmt::Debug for TelegramBot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelegramBot")
            .field("token_str", &"[redacted]")
            .field("token", &"[redacted]")
            .field("chat_id", &self.chat_id)
            .finish()
    }
}

impl TelegramBot {
    fn into_string(&self) -> ResultType<String> {
        let token =
            encrypt_vec_or_original_scoped(self.token_str.as_bytes(), KeyScope::Machine, 1024);
        if token.is_empty() && !self.token_str.is_empty() {
            bail!("machine credential key is unavailable")
        }
        let bot = TelegramBot {
            token,
            ..self.clone()
        };
        let s = serde_json::to_string(&bot)?;
        Ok(s)
    }

    fn save(&self) -> ResultType<()> {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if !crate::clanto::two_factor_store::save(
            crate::clanto::two_factor_store::IPC_BOT,
            self.plain(),
        ) {
            bail!("the service did not store the telegram bot");
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        Config::set_option("bot".to_owned(), self.into_string()?);
        Ok(())
    }

    /// Formato in chiaro per l'IPC locale: `chat_id\ntoken`.
    pub(crate) fn plain(&self) -> String {
        format!("{}\n{}", self.chat_id, self.token_str)
    }

    pub(crate) fn encrypt_plain(plain: &str) -> ResultType<String> {
        let Some((chat_id, token)) = plain.split_once('\n') else {
            bail!("invalid telegram bot data");
        };
        if chat_id.is_empty() || token.is_empty() {
            bail!("invalid telegram bot data");
        }
        TelegramBot {
            token_str: token.to_owned(),
            chat_id: chat_id.to_owned(),
            ..Default::default()
        }
        .into_string()
    }

    pub fn get() -> ResultType<Option<TelegramBot>> {
        let data = Config::get_option("bot");
        if data.is_empty() {
            return Ok(None);
        }
        let mut bot = serde_json::from_str::<TelegramBot>(&data)?;
        let (token, success, store_again) =
            decrypt_vec_or_original_scoped(&bot.token, KeyScope::Machine);
        if success {
            bot.token_str = String::from_utf8(token)?;
            if store_again {
                Config::set_option("bot".to_owned(), bot.into_string()?);
            }
            return Ok(Some(bot));
        }
        bail!("decrypt_vec_or_original telegram bot token failed")
    }
}

// The URL carries the bot token: never fall back to accepting an invalid certificate, and drop
// the URL from errors so the token stays out of the log.
async fn post_telegram(url: String, body: String) -> ResultType<String> {
    let resp = crate::hbbs_http::create_http_client_async(TlsType::Rustls, false)
        .post(url)
        .header("Content-Type", "application/json")
        .body(body)
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| anyhow!("{:?}", e.without_url()))?;
    resp.text()
        .await
        .map_err(|e| anyhow!("{:?}", e.without_url()))
}

// https://gist.github.com/dideler/85de4d64f66c1966788c1b2304b9caf1
pub async fn send_2fa_code_to_telegram(text: &str, bot: TelegramBot) -> ResultType<()> {
    let url = format!("https://api.telegram.org/bot{}/sendMessage", bot.token_str);
    let params = serde_json::json!({"chat_id": bot.chat_id, "text": text});
    post_telegram(url, params.to_string()).await?;
    Ok(())
}

pub fn get_chatid_telegram(bot_token: &str) -> ResultType<Option<String>> {
    let url = format!("https://api.telegram.org/bot{}/getUpdates", bot_token);
    // because caller is in tokio runtime, so we must run the request in a new thread.
    let handle = std::thread::spawn(move || -> ResultType<String> {
        hbb_common::tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(post_telegram(url, String::new()))
    });
    let resp = handle.join().map_err(|_| anyhow!("Thread panicked"))??;
    let value = serde_json::from_str::<serde_json::Value>(&resp).map_err(|e| anyhow!(e))?;

    // Check for an error_code in the response
    if let Some(error_code) = value.get("error_code").and_then(|code| code.as_i64()) {
        // If there's an error_code, try to use the description for the error message
        let description = value["description"]
            .as_str()
            .unwrap_or("Unknown error occurred");
        return Err(anyhow!(
            "Telegram API error: {} (error_code: {})",
            description,
            error_code
        ));
    }

    let chat_id = &value["result"][0]["message"]["chat"]["id"];
    let chat_id = if let Some(id) = chat_id.as_i64() {
        Some(id.to_string())
    } else if let Some(id) = chat_id.as_str() {
        Some(id.to_owned())
    } else {
        None
    };

    if let Some(chat_id) = chat_id.as_ref() {
        let bot = TelegramBot {
            token_str: bot_token.to_owned(),
            chat_id: chat_id.to_owned(),
            ..Default::default()
        };
        bot.save()?;
    }

    Ok(chat_id)
}

#[cfg(test)]
mod telegram_tests {
    use super::{post_telegram, TelegramBot};
    use hbb_common::tokio::{self, net::TcpListener};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[test]
    fn telegram_bot_debug_redacts_both_token_fields() {
        let bot = TelegramBot {
            token_str: "test-telegram-token".to_owned(),
            token: vec![17, 29, 43],
            chat_id: "test-chat".to_owned(),
        };
        let debug = format!("{bot:?}");

        assert!(!debug.contains(&bot.token_str));
        assert!(!debug.contains(&format!("{:?}", bot.token)));
        assert!(debug.contains(&bot.chat_id));
    }

    #[tokio::test]
    async fn telegram_request_has_no_tls_fallback_and_hides_the_token() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let attempts = Arc::new(AtomicUsize::new(0));
        let counter = attempts.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                counter.fetch_add(1, Ordering::SeqCst);
                drop(stream);
            }
        });
        let token = "123456:test-telegram-token";
        let url = format!("https://127.0.0.1:{port}/bot{token}/sendMessage");

        let err = post_telegram(url, String::new()).await.unwrap_err();

        assert!(!err.to_string().contains(token), "{err}");
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
    }
}
