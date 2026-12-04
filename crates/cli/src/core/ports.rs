use std::future::Future;
use std::pin::Pin;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Open-Closed lifecycle hook for optional Phase 2 profile synchronization.
///
/// Phase 1 Offline binds [`NoopProfileSync`] in `AppState` so handlers stay
/// decoupled from any remote sync transport.
pub trait ProfileSyncPort: Send + Sync {
    fn before_browser_launch<'a>(
        &'a self,
        _profile_id: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    fn after_browser_stop<'a>(&'a self, _profile_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

/// Default Phase 1 no-op adapter for offline/standalone execution.
#[derive(Debug, Default)]
pub struct NoopProfileSync;

impl ProfileSyncPort for NoopProfileSync {}
