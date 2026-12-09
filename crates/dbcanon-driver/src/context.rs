use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::{Mutex as AsyncMutex, Notify};

pub type DatabaseCancelFuture = Pin<Box<dyn Future<Output = Option<bool>> + Send + 'static>>;
pub type DatabaseCancelHook = Arc<dyn Fn() -> DatabaseCancelFuture + Send + Sync>;

#[derive(Clone, Default)]
pub struct QueryExecutionContext {
    state: Arc<ContextState>,
}

#[derive(Default)]
struct ContextState {
    cancelled: AtomicBool,
    hook: Mutex<Option<DatabaseCancelHook>>,
    outcome: Mutex<Option<Option<bool>>>,
    waiters: Notify,
    serialized_kill: AsyncMutex<()>,
}

impl QueryExecutionContext {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_cancelled(&self) -> bool {
        self.state.cancelled.load(Ordering::SeqCst)
    }

    pub async fn cancelled(&self) {
        let mut notified = Box::pin(self.state.waiters.notified());
        notified.as_mut().enable();
        if self.is_cancelled() {
            return;
        }
        notified.await;
    }

    pub fn register_database_cancel(&self, hook: DatabaseCancelHook) {
        if let Ok(mut guard) = self.state.hook.lock() {
            *guard = Some(hook);
        }
    }

    pub fn clear_database_cancel(&self) {
        if let Ok(mut guard) = self.state.hook.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = self.state.outcome.lock() {
            *guard = None;
        }
    }

    pub fn has_database_cancel(&self) -> bool {
        self.state
            .hook
            .lock()
            .map(|guard| guard.is_some())
            .unwrap_or(false)
    }

    pub async fn request_cancel(&self) -> Option<bool> {
        self.state.cancelled.store(true, Ordering::SeqCst);
        self.state.waiters.notify_waiters();
        self.cancel_in_database().await
    }

    pub async fn cancel_in_database(&self) -> Option<bool> {
        let hook = self
            .state
            .hook
            .lock()
            .ok()
            .and_then(|guard| guard.clone())?;
        let _serialized = self.state.serialized_kill.lock().await;
        if let Some(cached) = self.cached_outcome() {
            return cached;
        }
        let outcome = hook().await;
        if let Ok(mut guard) = self.state.outcome.lock() {
            *guard = Some(outcome);
        }
        outcome
    }

    fn cached_outcome(&self) -> Option<Option<bool>> {
        self.state.outcome.lock().ok().and_then(|guard| *guard)
    }
}

impl std::fmt::Debug for QueryExecutionContext {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("QueryExecutionContext")
            .field("cancelled", &self.is_cancelled())
            .field("database_cancel", &self.has_database_cancel())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
    use std::time::Duration;

    use super::*;

    fn counting_hook(calls: Arc<AtomicUsize>, answer: Option<bool>) -> DatabaseCancelHook {
        Arc::new(move || {
            let calls = Arc::clone(&calls);
            Box::pin(async move {
                calls.fetch_add(1, AtomicOrdering::SeqCst);
                answer
            })
        })
    }

    #[test]
    fn a_fresh_context_is_not_cancelled_and_has_no_database_hook() {
        let context = QueryExecutionContext::new();
        assert!(!context.is_cancelled());
        assert!(!context.has_database_cancel());
        assert_eq!(
            format!("{context:?}"),
            "QueryExecutionContext { cancelled: false, database_cancel: false }"
        );
    }

    #[tokio::test]
    async fn cancelling_without_a_database_hook_reports_nothing_instead_of_faking_success() {
        let context = QueryExecutionContext::new();
        assert_eq!(context.request_cancel().await, None);
        assert!(context.is_cancelled());
        assert_eq!(context.cancel_in_database().await, None);
    }

    #[tokio::test]
    async fn the_database_hook_is_invoked_once_and_its_answer_is_reused() {
        let calls = Arc::new(AtomicUsize::new(0));
        let context = QueryExecutionContext::new();
        context.register_database_cancel(counting_hook(Arc::clone(&calls), Some(true)));
        assert!(context.has_database_cancel());
        assert_eq!(context.request_cancel().await, Some(true));
        assert_eq!(context.cancel_in_database().await, Some(true));
        assert_eq!(calls.load(AtomicOrdering::SeqCst), 1);
        context.clear_database_cancel();
        assert!(!context.has_database_cancel());
        assert_eq!(context.cancel_in_database().await, None);
    }

    #[tokio::test]
    async fn a_database_hook_that_cannot_confirm_reports_false() {
        let calls = Arc::new(AtomicUsize::new(0));
        let context = QueryExecutionContext::new();
        context.register_database_cancel(counting_hook(calls, Some(false)));
        assert_eq!(context.request_cancel().await, Some(false));
    }

    #[tokio::test]
    async fn waiting_futures_wake_up_on_cancel() {
        let context = QueryExecutionContext::new();
        let waiter = {
            let context = context.clone();
            tokio::spawn(async move { context.cancelled().await })
        };
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!waiter.is_finished());
        context.request_cancel().await;
        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .expect("the waiter must observe the cancellation")
            .unwrap();
    }

    #[tokio::test]
    async fn a_context_cancelled_before_waiting_returns_immediately() {
        let context = QueryExecutionContext::new();
        context.request_cancel().await;
        tokio::time::timeout(Duration::from_secs(1), context.cancelled())
            .await
            .expect("an already cancelled context must not block");
    }
}
