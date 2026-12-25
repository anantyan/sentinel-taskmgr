use chrono::Utc;
use rand::RngCore;
use serde_json::json;
use uuid::Uuid;

use crate::application::ports::crypto_port::CryptoPort;
use crate::application::ports::node_port::NodePort;
use crate::domain::entities::pc_profile::{
    ConnectionMode, CreatePcProfileRequest, CreatePcProfileResponse, PcProfile,
    PcProfileSecretRecord, RotateTokenResponse, TestConnectionResponse, UpdatePcProfileRequest,
};
use crate::domain::errors::DomainError;
use crate::domain::repositories::{AuditRepository, PcProfileRepository};

pub fn profile_token_aad(id: &str) -> String {
    format!("pc_profiles:{id}:token")
}

pub fn generate_agent_token() -> String {
    let mut bytes = [0u8; 24];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    format!("stma_{}", hex::encode(bytes))
}

pub fn build_reverse_command(bind_addr: &str, token: &str) -> String {
    let port = bind_addr.rsplit(':').next().unwrap_or("9470");
    format!(
        "sentinel-taskmgr.exe --agent-connect ws://<HUB-LAN-OR-TAILSCALE-IP>:{port}/api/v1/agent/ws --agent-token {token}"
    )
}

pub fn validate_endpoint_url(
    mode: ConnectionMode,
    raw: Option<&str>,
) -> Result<Option<String>, DomainError> {
    let cleaned = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if mode == ConnectionMode::Direct {
        let Some(url) = &cleaned else {
            return Err(DomainError::Validation(
                "Endpoint URL wajib diisi untuk mode Direct Pull".into(),
            ));
        };
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err(DomainError::Validation(
                "Endpoint URL harus diawali http:// atau https://".into(),
            ));
        }
    }
    Ok(cleaned)
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn compute_is_online(profile: &PcProfile, remote_hub: &dyn NodePort) -> bool {
    match profile.mode {
        ConnectionMode::Local => true,
        ConnectionMode::Reverse => remote_hub.is_reverse_online(&profile.id),
        ConnectionMode::Direct => profile.endpoint_url.is_some(),
    }
}

pub async fn list_profiles(
    pc_repo: &dyn PcProfileRepository,
    remote_hub: &dyn NodePort,
) -> Result<Vec<PcProfile>, DomainError> {
    let mut profiles = pc_repo.list_profiles().await?;
    for p in &mut profiles {
        p.is_online = compute_is_online(p, remote_hub);
    }
    Ok(profiles)
}

pub async fn create_profile(
    pc_repo: &dyn PcProfileRepository,
    audit_repo: &dyn AuditRepository,
    crypto: &dyn CryptoPort,
    bind_addr: &str,
    actor: &str,
    req: CreatePcProfileRequest,
) -> Result<CreatePcProfileResponse, DomainError> {
    let name = req.name.trim().to_owned();
    if name.len() < 2 || name.len() > 64 {
        return Err(DomainError::Validation(
            "Nama PC profile harus 2–64 karakter".into(),
        ));
    }
    if req.mode == ConnectionMode::Local {
        return Err(DomainError::Validation(
            "Profile baru hanya boleh bertipe Direct Pull atau Reverse Agent".into(),
        ));
    }

    let endpoint_url = validate_endpoint_url(req.mode, req.endpoint_url.as_deref())?;
    let rustdesk_id = req
        .rustdesk_id
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let id = Uuid::now_v7().to_string();
    let supplied_token = req
        .token
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty());

    let generated_token = if req.mode == ConnectionMode::Reverse && supplied_token.is_none() {
        Some(generate_agent_token())
    } else {
        None
    };

    let raw_token = supplied_token.or(generated_token);
    let (encrypted_token, blind_index) = match &raw_token {
        Some(tok) => {
            let aad = profile_token_aad(&id);
            let enc = crypto.encrypt(tok, &aad)?;
            let idx = crypto.compute_blind_index(tok);
            (Some(enc), Some(idx))
        }
        None => (None, None),
    };

    let now = Utc::now();
    let profile = PcProfile {
        id: id.clone(),
        name: name.clone(),
        mode: req.mode,
        endpoint_url,
        has_token: encrypted_token.is_some(),
        rustdesk_id,
        os_label: None,
        cpu_label: None,
        is_default: false,
        is_online: false,
        created_at: now,
        updated_at: now,
    };

    let saved = pc_repo
        .create_profile(profile, encrypted_token, blind_index)
        .await?;

    let reverse_command = if req.mode == ConnectionMode::Reverse {
        raw_token
            .as_deref()
            .map(|t| build_reverse_command(bind_addr, t))
    } else {
        None
    };

    let _ = audit_repo
        .record_audit(
            "local".into(),
            actor.to_owned(),
            "profile.create".into(),
            name,
            "success".into(),
            Some(json!({ "profile_id": id, "mode": req.mode.as_str() }).to_string()),
        )
        .await;

    Ok(CreatePcProfileResponse {
        profile: saved,
        enrollment_token: if req.mode == ConnectionMode::Reverse {
            raw_token
        } else {
            None
        },
        reverse_command,
    })
}

pub async fn update_profile(
    pc_repo: &dyn PcProfileRepository,
    audit_repo: &dyn AuditRepository,
    crypto: &dyn CryptoPort,
    remote_hub: &dyn NodePort,
    actor: &str,
    id: &str,
    req: UpdatePcProfileRequest,
) -> Result<PcProfile, DomainError> {
    let name = req.name.trim().to_owned();
    if name.len() < 2 || name.len() > 64 {
        return Err(DomainError::Validation(
            "Nama PC profile harus 2–64 karakter".into(),
        ));
    }
    let endpoint_url = if id == "local" {
        None
    } else {
        validate_endpoint_url(req.mode, req.endpoint_url.as_deref())?
    };
    let rustdesk_id = req
        .rustdesk_id
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let (enc_update, blind_update) = match req
        .token
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
    {
        Some(tok) => {
            let aad = profile_token_aad(id);
            let enc = crypto.encrypt(&tok, &aad)?;
            let idx = crypto.compute_blind_index(&tok);
            (Some(Some(enc)), Some(Some(idx)))
        }
        None => (None, None),
    };

    let mut updated = pc_repo
        .update_profile(
            id,
            name.clone(),
            req.mode,
            endpoint_url,
            rustdesk_id,
            enc_update,
            blind_update,
        )
        .await?;

    updated.is_online = compute_is_online(&updated, remote_hub);

    let _ = audit_repo
        .record_audit(
            "local".into(),
            actor.to_owned(),
            "profile.update".into(),
            name,
            "success".into(),
            Some(json!({ "profile_id": id }).to_string()),
        )
        .await;

    Ok(updated)
}

pub async fn delete_profile(
    pc_repo: &dyn PcProfileRepository,
    audit_repo: &dyn AuditRepository,
    actor: &str,
    id: &str,
) -> Result<(), DomainError> {
    pc_repo.delete_profile(id).await?;

    let _ = audit_repo
        .record_audit(
            "local".into(),
            actor.to_owned(),
            "profile.delete".into(),
            id.to_owned(),
            "success".into(),
            None,
        )
        .await;

    Ok(())
}

pub async fn rotate_profile_token(
    pc_repo: &dyn PcProfileRepository,
    audit_repo: &dyn AuditRepository,
    crypto: &dyn CryptoPort,
    bind_addr: &str,
    actor: &str,
    id: &str,
) -> Result<RotateTokenResponse, DomainError> {
    let record = pc_repo
        .get_profile_secret(id)
        .await?
        .ok_or_else(|| DomainError::NotFound(format!("PC profile '{id}' not found")))?;

    if record.profile.mode == ConnectionMode::Local {
        return Err(DomainError::Validation(
            "Profile local tidak menggunakan remote agent token".into(),
        ));
    }

    let token = generate_agent_token();
    let aad = profile_token_aad(id);
    let enc = crypto.encrypt(&token, &aad)?;
    let idx = crypto.compute_blind_index(&token);

    pc_repo
        .update_profile(
            id,
            record.profile.name.clone(),
            record.profile.mode,
            record.profile.endpoint_url.clone(),
            record.profile.rustdesk_id.clone(),
            Some(Some(enc)),
            Some(Some(idx)),
        )
        .await?;

    let reverse_command = build_reverse_command(bind_addr, &token);

    let _ = audit_repo
        .record_audit(
            "local".into(),
            actor.to_owned(),
            "profile.rotate_token".into(),
            record.profile.name,
            "success".into(),
            None,
        )
        .await;

    Ok(RotateTokenResponse {
        profile_id: id.to_owned(),
        token,
        reverse_command,
    })
}

pub async fn test_profile_connection(
    pc_repo: &dyn PcProfileRepository,
    crypto: &dyn CryptoPort,
    remote_hub: &dyn NodePort,
    id: &str,
) -> Result<TestConnectionResponse, DomainError> {
    let record = pc_repo
        .get_profile_secret(id)
        .await?
        .ok_or_else(|| DomainError::NotFound(format!("PC profile '{id}' not found")))?;

    match record.profile.mode {
        ConnectionMode::Local => remote_hub.test_local_host().await,
        ConnectionMode::Reverse => {
            let online = remote_hub.is_reverse_online(&record.profile.id);
            let cpu_label = remote_hub
                .get_reverse_cpu_label(&record.profile.id)
                .or(record.profile.cpu_label);
            Ok(TestConnectionResponse {
                ok: online,
                mode: ConnectionMode::Reverse,
                latency_ms: 0,
                message: if online {
                    "Reverse WebSocket Agent aktif & mengirim telemetri live".into()
                } else {
                    "Belum ada Reverse Agent terhubung untuk profile ini".into()
                },
                remote_hostname: Some(record.profile.name),
                os_label: record.profile.os_label,
                cpu_label,
            })
        }
        ConnectionMode::Direct => {
            let endpoint = record.profile.endpoint_url.as_deref().ok_or_else(|| {
                DomainError::Validation("Endpoint URL kosong pada Direct Pull profile".into())
            })?;
            let decrypted = decrypt_profile_token(crypto, &record)?;
            let result = remote_hub
                .test_direct_endpoint(endpoint, decrypted.as_deref())
                .await;
            if result.os_label.is_some() || result.cpu_label.is_some() {
                let _ = pc_repo
                    .update_profile_metadata(
                        id,
                        result.os_label.clone(),
                        result.cpu_label.clone(),
                    )
                    .await;
            }
            Ok(result)
        }
    }
}

pub async fn authenticate_reverse_agent(
    pc_repo: &dyn PcProfileRepository,
    crypto: &dyn CryptoPort,
    raw_token: &str,
) -> Result<String, DomainError> {
    let token = raw_token.trim();
    if token.is_empty() {
        return Err(DomainError::Unauthorized(
            "Missing reverse agent token".into(),
        ));
    }

    let blind_idx = crypto.compute_blind_index(token);
    let record = pc_repo
        .find_by_token_blind_index(&blind_idx)
        .await?
        .ok_or_else(|| DomainError::Unauthorized("Unrecognized reverse agent token".into()))?;

    let enc = record
        .encrypted_token
        .as_deref()
        .ok_or_else(|| DomainError::Unauthorized("Profile has no enrolled token".into()))?;
    let aad = profile_token_aad(&record.profile.id);
    let stored_plaintext = crypto.decrypt(enc, &aad)?;
    if !constant_time_eq(token.as_bytes(), stored_plaintext.as_bytes()) {
        return Err(DomainError::Unauthorized(
            "Invalid reverse agent token".into(),
        ));
    }

    Ok(record.profile.id)
}

pub async fn resolve_target_profile(
    pc_repo: &dyn PcProfileRepository,
    raw_pc_id: Option<&str>,
) -> Result<PcProfileSecretRecord, DomainError> {
    let pc_id = raw_pc_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("local");
    if let Some(found) = pc_repo.get_profile_secret(pc_id).await? {
        return Ok(found);
    }
    if pc_id == "local" {
        let now = Utc::now();
        return Ok(PcProfileSecretRecord {
            profile: PcProfile {
                id: "local".into(),
                name: "Local PC".into(),
                mode: ConnectionMode::Local,
                endpoint_url: None,
                has_token: false,
                rustdesk_id: None,
                os_label: None,
                cpu_label: None,
                is_default: true,
                is_online: true,
                created_at: now,
                updated_at: now,
            },
            encrypted_token: None,
            token_blind_index: None,
        });
    }
    Err(DomainError::NotFound(format!(
        "PC profile '{pc_id}' not found"
    )))
}

pub fn decrypt_profile_token(
    crypto: &dyn CryptoPort,
    record: &PcProfileSecretRecord,
) -> Result<Option<String>, DomainError> {
    match &record.encrypted_token {
        Some(enc) => {
            let aad = profile_token_aad(&record.profile.id);
            crypto.decrypt(enc, &aad).map(Some)
        }
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::security::aes_gcm_adapter::AesGcmCryptoAdapter;

    const TEST_AES_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const TEST_HMAC_KEY: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    #[test]
    fn test_validate_endpoint_url_modes() {
        assert!(validate_endpoint_url(ConnectionMode::Direct, None).is_err());
        assert!(validate_endpoint_url(ConnectionMode::Direct, Some("   ")).is_err());
        assert!(
            validate_endpoint_url(ConnectionMode::Direct, Some("ftp://10.0.0.2:9470")).is_err()
        );
        assert_eq!(
            validate_endpoint_url(ConnectionMode::Direct, Some("  http://100.64.0.2:9470  "))
                .unwrap(),
            Some("http://100.64.0.2:9470".into())
        );
        assert_eq!(
            validate_endpoint_url(ConnectionMode::Direct, Some("https://node.example:9470"))
                .unwrap(),
            Some("https://node.example:9470".into())
        );
        assert_eq!(
            validate_endpoint_url(ConnectionMode::Reverse, None).unwrap(),
            None
        );
        assert_eq!(
            validate_endpoint_url(ConnectionMode::Local, Some("  ")).unwrap(),
            None
        );
    }

    #[test]
    fn test_generate_agent_token_format_and_uniqueness() {
        let t1 = generate_agent_token();
        let t2 = generate_agent_token();
        assert!(t1.starts_with("stma_"));
        assert_eq!(t1.len(), 5 + 48);
        assert!(t1[5..].chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(t1, t2);
    }

    #[test]
    fn test_constant_time_eq_cases() {
        assert!(constant_time_eq(b"stma_abc", b"stma_abc"));
        assert!(!constant_time_eq(b"stma_abc", b"stma_abd"));
        assert!(!constant_time_eq(b"stma_abc", b"stma_ab"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn test_aes_gcm_round_trip_with_legacy_aad() {
        let crypto = AesGcmCryptoAdapter::new(TEST_AES_KEY, TEST_HMAC_KEY).unwrap();
        let id = "01950000-0000-7000-8000-000000000042";
        let legacy_aad = format!("pc_profiles:{id}:token");
        assert_eq!(profile_token_aad(id), legacy_aad);

        let token = generate_agent_token();
        let ciphertext = crypto.encrypt(&token, &legacy_aad).unwrap();
        assert!(!ciphertext.contains(&token));

        let now = Utc::now();
        let record = PcProfileSecretRecord {
            profile: PcProfile {
                id: id.into(),
                name: "Legacy PC".into(),
                mode: ConnectionMode::Reverse,
                endpoint_url: None,
                has_token: true,
                rustdesk_id: None,
                os_label: None,
                cpu_label: None,
                is_default: false,
                is_online: false,
                created_at: now,
                updated_at: now,
            },
            encrypted_token: Some(ciphertext.clone()),
            token_blind_index: Some(crypto.compute_blind_index(&token)),
        };

        assert_eq!(
            decrypt_profile_token(&crypto, &record).unwrap(),
            Some(token)
        );
        assert!(crypto
            .decrypt(&ciphertext, "pc_profiles:other-id:token")
            .is_err());
    }
}
