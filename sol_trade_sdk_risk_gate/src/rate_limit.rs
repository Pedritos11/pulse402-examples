//! Free-tier limiter for the pump.fun pool: 30 requests/minute and 10,000/month.
//! The refresher waits here. The buy path never calls this.

use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::time::sleep;

/// Pulse402 free-key pump.fun pool limits.
pub const FREE_TIER_RPM: u32 = 30;
pub const FREE_TIER_MONTHLY: u32 = 10_000;

#[derive(Debug)]
struct Window {
    minute_start: Instant,
    minute_count: u32,
    month_count: u32,
}

/// In-process limiter. Monthly count is not persisted across restarts.
pub struct FreeTierLimiter {
    rpm: u32,
    monthly: u32,
    inner: Mutex<Window>,
}

impl FreeTierLimiter {
    pub fn new(rpm: u32, monthly: u32) -> Self {
        Self {
            rpm: rpm.max(1),
            monthly: monthly.max(1),
            inner: Mutex::new(Window {
                minute_start: Instant::now(),
                minute_count: 0,
                month_count: 0,
            }),
        }
    }

    pub fn free_tier() -> Self {
        Self::new(FREE_TIER_RPM, FREE_TIER_MONTHLY)
    }

    /// Wait until a request is allowed. Returns `false` when the monthly cap is used up.
    pub async fn acquire(&self) -> bool {
        loop {
            match self.try_acquire() {
                Acquire::Allowed => return true,
                Acquire::MonthlyExhausted => {
                    tracing::error!(
                        "Pulse402 free-tier monthly pump.fun cap reached ({}); refresher will skip fetches",
                        self.monthly
                    );
                    return false;
                }
                Acquire::Wait(delay) => sleep(delay).await,
            }
        }
    }

    pub fn try_acquire(&self) -> Acquire {
        let mut window = match self.inner.lock() {
            Ok(guard) => guard,
            Err(_) => {
                tracing::error!("rate limiter lock poisoned");
                return Acquire::MonthlyExhausted;
            }
        };
        if window.month_count >= self.monthly {
            return Acquire::MonthlyExhausted;
        }
        let now = Instant::now();
        if now.duration_since(window.minute_start) >= Duration::from_secs(60) {
            window.minute_start = now;
            window.minute_count = 0;
        }
        if window.minute_count >= self.rpm {
            let elapsed = now.duration_since(window.minute_start);
            let wait = Duration::from_secs(60).saturating_sub(elapsed);
            return Acquire::Wait(wait.max(Duration::from_millis(10)));
        }
        window.minute_count += 1;
        window.month_count += 1;
        Acquire::Allowed
    }

    pub fn month_count(&self) -> u32 {
        self.inner.lock().map(|w| w.month_count).unwrap_or(0)
    }

    pub fn minute_count(&self) -> u32 {
        self.inner.lock().map(|w| w.minute_count).unwrap_or(0)
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum Acquire {
    Allowed,
    Wait(Duration),
    MonthlyExhausted,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpm_blocks_the_next_request_in_the_same_minute() {
        let limiter = FreeTierLimiter::new(2, 100);
        assert_eq!(limiter.try_acquire(), Acquire::Allowed);
        assert_eq!(limiter.try_acquire(), Acquire::Allowed);
        match limiter.try_acquire() {
            Acquire::Wait(_) => {}
            other => panic!("expected wait, got {other:?}"),
        }
        assert_eq!(limiter.minute_count(), 2);
    }

    #[test]
    fn monthly_cap_stops_further_requests() {
        let limiter = FreeTierLimiter::new(30, 1);
        assert_eq!(limiter.try_acquire(), Acquire::Allowed);
        assert_eq!(limiter.try_acquire(), Acquire::MonthlyExhausted);
    }
}
