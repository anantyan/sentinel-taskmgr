use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionMode {
    Local,
    Direct,
    Reverse,
}

impl ConnectionMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Direct => "direct",
            Self::Reverse => "reverse",
        }
    }

    pub fn from_db(val: &str) -> Self {
        match val {
            "direct" => Self::Direct,
            "reverse" => Self::Reverse,
            _ => Self::Local,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct PcProfile {
    pub id: String,
    pub name: String,
    pub mode: ConnectionMode,
    pub endpoint_url: Option<String>,
    pub has_token: bool,
    pub rustdesk_id: Option<String>,
    pub os_label: Option<String>,
    pub cpu_label: Option<String>,
    pub is_default: bool,
    #[serde(default)]
    pub is_online: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct PcProfileSecretRecord {
    pub profile: PcProfile,
    pub encrypted_token: Option<String>,
    pub token_blind_index: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct CreatePcProfileRequest {
    pub name: String,
    pub mode: ConnectionMode,
    #[ts(optional = nullable)]
    pub endpoint_url: Option<String>,
    #[ts(optional = nullable)]
    pub token: Option<String>,
    #[ts(optional = nullable)]
    pub rustdesk_id: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct CreatePcProfileResponse {
    pub profile: PcProfile,
    pub enrollment_token: Option<String>,
    pub reverse_command: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct UpdatePcProfileRequest {
    pub name: String,
    pub mode: ConnectionMode,
    #[ts(optional = nullable)]
    pub endpoint_url: Option<String>,
    #[ts(optional = nullable)]
    pub token: Option<String>,
    #[ts(optional = nullable)]
    pub rustdesk_id: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct RotateTokenResponse {
    pub profile_id: String,
    pub token: String,
    pub reverse_command: String,
}

#[derive(Debug, Serialize, TS)]
pub struct TestConnectionResponse {
    pub ok: bool,
    pub mode: ConnectionMode,
    #[ts(type = "number")]
    pub latency_ms: u64,
    pub message: String,
    pub remote_hostname: Option<String>,
    pub os_label: Option<String>,
    pub cpu_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct AppPreferences {
    pub default_start_page: String,
    pub update_speed: String,
    pub theme: String,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            default_start_page: "/processes".into(),
            update_speed: "normal".into(),
            theme: "dark".into(),
        }
    }
}

#[derive(Debug, Deserialize, TS)]
pub struct UpdatePreferencesRequest {
    pub default_start_page: String,
    pub update_speed: String,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub theme: Option<String>,
}
