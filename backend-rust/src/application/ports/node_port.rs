use crate::domain::entities::pc_profile::TestConnectionResponse;
use crate::domain::errors::DomainError;
use crate::domain::repositories::BoxFuture;

pub trait NodePort: Send + Sync {
    fn is_reverse_online(&self, pc_id: &str) -> bool;
    fn get_reverse_cpu_label(&self, pc_id: &str) -> Option<String>;
    fn test_direct_endpoint<'a>(
        &'a self,
        endpoint_url: &'a str,
        bearer_token: Option<&'a str>,
    ) -> BoxFuture<'a, TestConnectionResponse>;
    fn test_local_host(&self) -> BoxFuture<'_, Result<TestConnectionResponse, DomainError>>;
}
