use crate::domain::entities::pc_profile::{AppPreferences, UpdatePreferencesRequest};
use crate::domain::errors::DomainError;
use crate::domain::repositories::{AuditRepository, PcProfileRepository};

pub const ALLOWED_START_PAGES: &[&str] = &[
    "/processes",
    "/performance",
    "/startup",
    "/users",
    "/details",
    "/services",
    "/kill-switch",
    "/settings",
];

pub const ALLOWED_SPEEDS: &[&str] = &["high", "normal", "low", "paused"];

pub const ALLOWED_THEMES: &[&str] = &["dark", "light"];

pub async fn get_preferences(
    pc_repo: &dyn PcProfileRepository,
) -> Result<AppPreferences, DomainError> {
    let mut prefs = pc_repo.get_preferences().await?;
    if !ALLOWED_START_PAGES.contains(&prefs.default_start_page.as_str()) {
        prefs.default_start_page = "/processes".into();
    }
    if !ALLOWED_SPEEDS.contains(&prefs.update_speed.as_str()) {
        prefs.update_speed = "normal".into();
    }
    if !ALLOWED_THEMES.contains(&prefs.theme.as_str()) {
        prefs.theme = "dark".into();
    }
    Ok(prefs)
}

pub async fn update_preferences(
    pc_repo: &dyn PcProfileRepository,
    audit_repo: &dyn AuditRepository,
    actor: &str,
    req: UpdatePreferencesRequest,
) -> Result<AppPreferences, DomainError> {
    let start_page = req.default_start_page.trim().to_owned();
    if !ALLOWED_START_PAGES.contains(&start_page.as_str()) {
        return Err(DomainError::Validation(format!(
            "Invalid default_start_page '{start_page}'"
        )));
    }
    let speed = req.update_speed.trim().to_ascii_lowercase();
    if !ALLOWED_SPEEDS.contains(&speed.as_str()) {
        return Err(DomainError::Validation(format!(
            "Invalid update_speed '{speed}'"
        )));
    }
    let theme = match req.theme {
        Some(raw) => {
            let normalized = raw.trim().to_ascii_lowercase();
            if !ALLOWED_THEMES.contains(&normalized.as_str()) {
                return Err(DomainError::Validation(format!(
                    "Invalid theme '{normalized}'"
                )));
            }
            normalized
        }
        None => get_preferences(pc_repo).await?.theme,
    };

    let saved = pc_repo
        .save_preferences(AppPreferences {
            default_start_page: start_page,
            update_speed: speed,
            theme,
        })
        .await?;

    let _ = audit_repo
        .record_audit(
            "local".into(),
            actor.to_owned(),
            "settings.update".into(),
            "preferences".into(),
            "success".into(),
            None,
        )
        .await;

    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entities::pc_profile::{ConnectionMode, PcProfile, PcProfileSecretRecord};
    use crate::domain::entities::watchdog::AuditLogEntry;
    use crate::domain::repositories::BoxFuture;
    use std::sync::Mutex;

    struct FakePrefsRepo(Mutex<AppPreferences>);
    struct NoopAuditRepo;

    impl PcProfileRepository for FakePrefsRepo {
        fn list_profiles(&self) -> BoxFuture<'_, Result<Vec<PcProfile>, DomainError>> {
            unimplemented!()
        }
        fn ensure_local_profile(
            &self,
            _: String,
            _: String,
            _: String,
        ) -> BoxFuture<'_, Result<PcProfile, DomainError>> {
            unimplemented!()
        }
        fn get_profile_secret<'a>(
            &'a self,
            _: &'a str,
        ) -> BoxFuture<'a, Result<Option<PcProfileSecretRecord>, DomainError>> {
            unimplemented!()
        }
        fn find_by_token_blind_index<'a>(
            &'a self,
            _: &'a str,
        ) -> BoxFuture<'a, Result<Option<PcProfileSecretRecord>, DomainError>> {
            unimplemented!()
        }
        fn create_profile(
            &self,
            _: PcProfile,
            _: Option<String>,
            _: Option<String>,
        ) -> BoxFuture<'_, Result<PcProfile, DomainError>> {
            unimplemented!()
        }
        fn update_profile<'a>(
            &'a self,
            _: &'a str,
            _: String,
            _: ConnectionMode,
            _: Option<String>,
            _: Option<String>,
            _: Option<Option<String>>,
            _: Option<Option<String>>,
        ) -> BoxFuture<'a, Result<PcProfile, DomainError>> {
            unimplemented!()
        }
        fn update_profile_metadata<'a>(
            &'a self,
            _: &'a str,
            _: Option<String>,
            _: Option<String>,
        ) -> BoxFuture<'a, Result<(), DomainError>> {
            unimplemented!()
        }
        fn delete_profile<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<(), DomainError>> {
            unimplemented!()
        }
        fn get_preferences(&self) -> BoxFuture<'_, Result<AppPreferences, DomainError>> {
            let prefs = self.0.lock().unwrap().clone();
            Box::pin(async move { Ok(prefs) })
        }
        fn save_preferences(
            &self,
            prefs: AppPreferences,
        ) -> BoxFuture<'_, Result<AppPreferences, DomainError>> {
            *self.0.lock().unwrap() = prefs.clone();
            Box::pin(async move { Ok(prefs) })
        }
    }

    impl AuditRepository for NoopAuditRepo {
        fn record_audit(
            &self,
            _: String,
            _: String,
            _: String,
            _: String,
            _: String,
            _: Option<String>,
        ) -> BoxFuture<'_, Result<(), DomainError>> {
            Box::pin(async { Ok(()) })
        }
        fn list_audits<'a>(
            &'a self,
            _: &'a str,
            _: i64,
        ) -> BoxFuture<'a, Result<Vec<AuditLogEntry>, DomainError>> {
            unimplemented!()
        }
    }

    #[tokio::test]
    async fn test_get_preferences_normalizes_corrupted_values() {
        let repo = FakePrefsRepo(Mutex::new(AppPreferences {
            default_start_page: "/invalid".into(),
            update_speed: "turbo".into(),
            theme: "neon".into(),
        }));
        let prefs = get_preferences(&repo).await.unwrap();
        assert_eq!(prefs.default_start_page, "/processes");
        assert_eq!(prefs.update_speed, "normal");
        assert_eq!(prefs.theme, "dark");
    }

    #[tokio::test]
    async fn test_update_preferences_preserves_theme_when_omitted() {
        let repo = FakePrefsRepo(Mutex::new(AppPreferences {
            default_start_page: "/processes".into(),
            update_speed: "normal".into(),
            theme: "light".into(),
        }));
        let audit = NoopAuditRepo;

        let updated = update_preferences(
            &repo,
            &audit,
            "arya",
            UpdatePreferencesRequest {
                default_start_page: " /services ".into(),
                update_speed: " HIGH ".into(),
                theme: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(updated.default_start_page, "/services");
        assert_eq!(updated.update_speed, "high");
        assert_eq!(updated.theme, "light");
    }
}
