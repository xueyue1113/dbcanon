use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::NotifyError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetryPolicy {
    #[serde(default = "default_attempts")]
    pub attempts: usize,
    #[serde(default = "default_delay_ms")]
    pub base_delay_ms: u64,
}

fn default_attempts() -> usize {
    3
}

fn default_delay_ms() -> u64 {
    300
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            attempts: default_attempts(),
            base_delay_ms: default_delay_ms(),
        }
    }
}

impl RetryPolicy {
    pub fn attempts(&self) -> usize {
        self.attempts.max(1)
    }

    pub fn delay(&self, attempt: usize) -> Duration {
        Duration::from_millis(self.base_delay_ms.saturating_mul(attempt as u64))
    }
}

pub fn retry_transient<T, F>(policy: &RetryPolicy, mut operation: F) -> Result<T, NotifyError>
where
    F: FnMut(usize) -> Result<T, NotifyError>,
{
    let attempts = policy.attempts();
    let mut last: Option<NotifyError> = None;
    for attempt in 1..=attempts {
        match operation(attempt) {
            Ok(value) => return Ok(value),
            Err(error) if error.is_transient() && attempt < attempts => {
                let delay = policy.delay(attempt);
                if !delay.is_zero() {
                    thread::sleep(delay);
                }
                last = Some(error);
            }
            Err(error) => return Err(error),
        }
    }
    Err(last.unwrap_or_else(|| NotifyError::transient("notification failed without a reason")))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn transient_failures_are_retried_until_attempts_run_out() {
        let calls = Cell::new(0);
        let policy = RetryPolicy {
            attempts: 3,
            base_delay_ms: 0,
        };
        let result: Result<(), NotifyError> = retry_transient(&policy, |_| {
            calls.set(calls.get() + 1);
            Err(NotifyError::transient("socket reset"))
        });
        assert!(result.is_err());
        assert_eq!(calls.get(), 3);
        assert!(result.unwrap_err().is_transient());
    }

    #[test]
    fn permanent_failures_stop_immediately_and_success_short_circuits() {
        let policy = RetryPolicy {
            attempts: 5,
            base_delay_ms: 0,
        };
        let calls = Cell::new(0);
        let permanent: Result<(), NotifyError> = retry_transient(&policy, |_| {
            calls.set(calls.get() + 1);
            Err(NotifyError::permanent("bad credentials"))
        });
        assert!(permanent.is_err());
        assert_eq!(calls.get(), 1);

        let calls = Cell::new(0);
        let ok = retry_transient(&policy, |attempt| {
            calls.set(calls.get() + 1);
            if attempt == 2 {
                Ok(attempt)
            } else {
                Err(NotifyError::transient("timeout"))
            }
        });
        assert_eq!(ok.unwrap(), 2);
        assert_eq!(calls.get(), 2);
    }
}
