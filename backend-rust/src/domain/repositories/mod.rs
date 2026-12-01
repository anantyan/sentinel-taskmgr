use std::future::Future;
use std::pin::Pin;

use crate::domain::entities::auth::{AdminUser, RefreshTokenRecord};
use crate::domain::entities::pc_profile::{
    AppPreferences, ConnectionMode, PcProfile, PcProfileSecretRecord,
};
use crate::domain::entities::watchdog::{
    AuditLogEntry, SpikeEvent, UpdateWatchdogRuleRequest, WatchdogRule, WhitelistEntry,
};
use crate::domain::errors::DomainError;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait AuthRepository: Send + Sync {
    fn count_users(&self) -> BoxFuture<'_, Result<i64, DomainError>>;
    fn find_by_username<'a>(
        &'a self,
        username: &'a str,
    ) -> BoxFuture<'a, Result<Option<AdminUser>, DomainError>>;
    fn find_by_id<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFuture<'a, Result<Option<AdminUser>, DomainError>>;
    fn create_user(&self, user: AdminUser) -> BoxFuture<'_, Result<(), DomainError>>;
    fn update_pin_hash<'a>(
        &'a self,
        user_id: &'a str,
        pin_hash: &'a str,
    ) -> BoxFuture<'a, Result<(), DomainError>>;
    fn save_refresh_token(
        &self,
        record: RefreshTokenRecord,
    ) -> BoxFuture<'_, Result<(), DomainError>>;
    fn find_refresh_token<'a>(
        &'a self,
        jti: &'a str,
    ) -> BoxFuture<'a, Result<Option<RefreshTokenRecord>, DomainError>>;
    fn revoke_refresh_token<'a>(&'a self, jti: &'a str) -> BoxFuture<'a, Result<(), DomainError>>;
    fn revoke_refresh_family<'a>(
        &'a self,
        family_id: &'a str,
    ) -> BoxFuture<'a, Result<(), DomainError>>;
}

pub trait PcProfileRepository: Send + Sync {
    fn list_profiles(&self) -> BoxFuture<'_, Result<Vec<PcProfile>, DomainError>>;
    fn ensure_local_profile(
        &self,
        name: String,
        os_label: String,
        cpu_label: String,
    ) -> BoxFuture<'_, Result<PcProfile, DomainError>>;
    fn get_profile_secret<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFuture<'a, Result<Option<PcProfileSecretRecord>, DomainError>>;
    fn find_by_token_blind_index<'a>(
        &'a self,
        blind_index: &'a str,
    ) -> BoxFuture<'a, Result<Option<PcProfileSecretRecord>, DomainError>>;
    fn create_profile(
        &self,
        profile: PcProfile,
        encrypted_token: Option<String>,
        blind_index: Option<String>,
    ) -> BoxFuture<'_, Result<PcProfile, DomainError>>;
    #[allow(clippy::too_many_arguments)]
    fn update_profile<'a>(
        &'a self,
        id: &'a str,
        name: String,
        mode: ConnectionMode,
        endpoint_url: Option<String>,
        rustdesk_id: Option<String>,
        encrypted_token: Option<Option<String>>,
        blind_index: Option<Option<String>>,
    ) -> BoxFuture<'a, Result<PcProfile, DomainError>>;
    fn update_profile_metadata<'a>(
        &'a self,
        id: &'a str,
        os_label: Option<String>,
        cpu_label: Option<String>,
    ) -> BoxFuture<'a, Result<(), DomainError>>;
    fn delete_profile<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), DomainError>>;
    fn get_preferences(&self) -> BoxFuture<'_, Result<AppPreferences, DomainError>>;
    fn save_preferences(
        &self,
        prefs: AppPreferences,
    ) -> BoxFuture<'_, Result<AppPreferences, DomainError>>;
}

pub trait AuditRepository: Send + Sync {
    fn record_audit(
        &self,
        pc_id: String,
        actor: String,
        action: String,
        target: String,
        outcome: String,
        detail_json: Option<String>,
    ) -> BoxFuture<'_, Result<(), DomainError>>;

    fn list_audits<'a>(
        &'a self,
        pc_id: &'a str,
        limit: i64,
    ) -> BoxFuture<'a, Result<Vec<AuditLogEntry>, DomainError>>;
}

pub trait WatchdogRepository: Send + Sync {
    fn list_rules<'a>(
        &'a self,
        pc_id: &'a str,
    ) -> BoxFuture<'a, Result<Vec<WatchdogRule>, DomainError>>;

    fn create_rule(&self, rule: WatchdogRule) -> BoxFuture<'_, Result<WatchdogRule, DomainError>>;

    fn update_rule<'a>(
        &'a self,
        id: &'a str,
        req: UpdateWatchdogRuleRequest,
    ) -> BoxFuture<'a, Result<WatchdogRule, DomainError>>;

    fn delete_rule<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), DomainError>>;

    fn seed_default_rules_if_empty<'a>(
        &'a self,
        pc_id: &'a str,
    ) -> BoxFuture<'a, Result<(), DomainError>>;

    fn list_whitelist<'a>(
        &'a self,
        pc_id: &'a str,
    ) -> BoxFuture<'a, Result<Vec<WhitelistEntry>, DomainError>>;

    fn add_whitelist(
        &self,
        entry: WhitelistEntry,
    ) -> BoxFuture<'_, Result<WhitelistEntry, DomainError>>;

    fn remove_whitelist<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), DomainError>>;

    fn record_spike(&self, event: SpikeEvent) -> BoxFuture<'_, Result<(), DomainError>>;

    fn list_spikes<'a>(
        &'a self,
        pc_id: &'a str,
        limit: i64,
    ) -> BoxFuture<'a, Result<Vec<SpikeEvent>, DomainError>>;
}
