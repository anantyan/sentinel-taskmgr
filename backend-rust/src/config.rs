use clap::{Parser, ValueEnum};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CookieSecureMode {
    Auto,
    True,
    False,
}

impl CookieSecureMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::True => "true",
            Self::False => "false",
        }
    }
}

#[derive(Debug, Clone, Parser)]
#[command(name = "sentinel-taskmgr", version, about = "Unified Windows 11 Remote Task Manager & Kill-Switch Engine")]
pub struct AppConfig {
    /// Socket address to bind HTTP/WS server
    #[arg(long, env = "SENTINEL_BIND", default_value = "0.0.0.0:9470")]
    pub bind: String,

    /// Directory where SQLite database and generated cryptographic keys are stored
    #[arg(long, env = "SENTINEL_DATA_DIR", default_value = "./data")]
    pub data_dir: PathBuf,

    /// Directory containing compiled static React Vite SPA assets
    #[arg(long, env = "SENTINEL_STATIC_DIR", default_value = "./static-web")]
    pub static_dir: PathBuf,

    /// Secure flag behavior for HttpOnly refresh cookie ('auto' inspects X-Forwarded-Proto: https)
    #[arg(long, env = "COOKIE_SECURE", value_enum, default_value_t = CookieSecureMode::Auto)]
    pub cookie_secure: CookieSecureMode,

    /// Optional explicit CORS origin for local Vite dev (e.g. http://localhost:5173)
    #[arg(long, env = "SENTINEL_CORS_ORIGIN")]
    pub cors_origin: Option<String>,

    /// 32-byte hex AES-256-GCM master key (auto-generated into data/keys.json if omitted)
    #[arg(long, env = "SENTINEL_AES_MASTER_KEY")]
    pub aes_master_key: Option<String>,

    /// 32-byte hex HMAC-SHA256 blind index secret (auto-generated into data/keys.json if omitted)
    #[arg(long, env = "SENTINEL_HMAC_SECRET")]
    pub hmac_secret: Option<String>,

    /// 32-byte hex Ed25519 JWT signing seed (auto-generated into data/keys.json if omitted)
    #[arg(long, env = "SENTINEL_ED25519_SEED")]
    pub ed25519_seed: Option<String>,

    /// Outbound WebSocket Control Hub URL for Reverse Agent mode (e.g. ws://100.x.y.z:9470/api/v1/agent/ws)
    #[arg(long, env = "SENTINEL_AGENT_CONNECT")]
    pub agent_connect: Option<String>,

    /// Enrollment token for Reverse Agent mode authentication against the Control Hub
    #[arg(long, env = "SENTINEL_AGENT_TOKEN")]
    pub agent_token: Option<String>,

    /// Optional display label override reported by Reverse Agent
    #[arg(long, env = "SENTINEL_AGENT_NAME")]
    pub agent_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CryptographicKeyBundle {
    pub aes_master_key_hex: String,
    pub hmac_secret_hex: String,
    pub ed25519_seed_hex: String,
}

impl CryptographicKeyBundle {
    pub fn generate_random() -> Self {
        Self {
            aes_master_key_hex: random_hex_32(),
            hmac_secret_hex: random_hex_32(),
            ed25519_seed_hex: random_hex_32(),
        }
    }

    /// Loads keys from environment overrides or persists a CSPRNG key bundle into `data_dir/keys.json`.
    pub fn load_or_create(config: &AppConfig) -> Result<Self, String> {
        if let (Some(aes), Some(hmac), Some(ed)) = (
            &config.aes_master_key,
            &config.hmac_secret,
            &config.ed25519_seed,
        ) {
            return Ok(Self {
                aes_master_key_hex: aes.clone(),
                hmac_secret_hex: hmac.clone(),
                ed25519_seed_hex: ed.clone(),
            });
        }

        fs::create_dir_all(&config.data_dir)
            .map_err(|e| format!("Failed to create data directory: {e}"))?;
        let key_path = Path::new(&config.data_dir).join("keys.json");

        if key_path.exists() {
            let raw = fs::read_to_string(&key_path)
                .map_err(|e| format!("Failed to read keys.json: {e}"))?;
            let mut parsed: Self = serde_json::from_str(&raw)
                .map_err(|e| format!("Invalid keys.json format: {e}"))?;

            if let Some(aes) = &config.aes_master_key {
                parsed.aes_master_key_hex = aes.clone();
            }
            if let Some(hmac) = &config.hmac_secret {
                parsed.hmac_secret_hex = hmac.clone();
            }
            if let Some(ed) = &config.ed25519_seed {
                parsed.ed25519_seed_hex = ed.clone();
            }
            return Ok(parsed);
        }

        let mut bundle = Self::generate_random();
        if let Some(aes) = &config.aes_master_key {
            bundle.aes_master_key_hex = aes.clone();
        }
        if let Some(hmac) = &config.hmac_secret {
            bundle.hmac_secret_hex = hmac.clone();
        }
        if let Some(ed) = &config.ed25519_seed {
            bundle.ed25519_seed_hex = ed.clone();
        }

        let json = serde_json::to_string_pretty(&bundle)
            .map_err(|e| format!("Failed to serialize keys.json: {e}"))?;
        fs::write(&key_path, json).map_err(|e| format!("Failed to write keys.json: {e}"))?;
        Ok(bundle)
    }
}

fn random_hex_32() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}
