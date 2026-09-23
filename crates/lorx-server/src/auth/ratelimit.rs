//! Fixed-window rate limits, per key ("signin:ip:1.2.3.4", "signin:acct:<user id>"). In
//! memory, per server process.
//!
//! Expired windows are swept at most once a minute, so a flood of distinct keys costs one
//! sweep per minute rather than a scan on every request; per-IP limits are checked first
//! everywhere, which caps how fast any one client can create keys.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

struct Window {
    start: Instant,
    len: Duration,
    count: u32,
}

pub struct RateLimiter {
    inner: Mutex<Inner>,
}

struct Inner {
    windows: HashMap<String, Window>,
    last_sweep: Instant,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self {
            inner: Mutex::new(Inner {
                windows: HashMap::new(),
                last_sweep: Instant::now(),
            }),
        }
    }
}

impl RateLimiter {
    fn with<R>(&self, f: impl FnOnce(&mut HashMap<String, Window>, Instant) -> R) -> R {
        let now = Instant::now();
        let mut inner = self.inner.lock().expect("rate limiter lock");
        if now.duration_since(inner.last_sweep) >= Duration::from_secs(60) {
            inner
                .windows
                .retain(|_, w| now.duration_since(w.start) < w.len);
            inner.last_sweep = now;
        }
        f(&mut inner.windows, now)
    }

    /// Counts one hit on `key`. Errs with the time until the window reopens once `max` hits
    /// happened within `window`.
    pub fn hit(&self, key: &str, max: u32, window: Duration) -> Result<(), Duration> {
        self.with(|map, now| {
            let w = map.entry(key.to_owned()).or_insert(Window {
                start: now,
                len: window,
                count: 0,
            });
            if now.duration_since(w.start) >= w.len {
                *w = Window {
                    start: now,
                    len: window,
                    count: 0,
                };
            }
            if w.count >= max {
                return Err(w.len.saturating_sub(now.duration_since(w.start)));
            }
            w.count += 1;
            Ok(())
        })
    }

    /// Whether `key` is over its limit, without counting a hit (for limits that only count
    /// failures, such as wrong passwords).
    pub fn check(&self, key: &str, max: u32) -> Result<(), Duration> {
        self.with(|map, now| match map.get(key) {
            Some(w) if now.duration_since(w.start) < w.len && w.count >= max => {
                Err(w.len.saturating_sub(now.duration_since(w.start)))
            }
            _ => Ok(()),
        })
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.inner.lock().unwrap().windows.len()
    }

    #[cfg(test)]
    fn force_sweep_due(&self) {
        self.inner.lock().unwrap().last_sweep = Instant::now() - Duration::from_secs(61);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_up_to_max_then_refuses() {
        let rl = RateLimiter::default();
        for _ in 0..3 {
            rl.hit("k", 3, Duration::from_secs(60)).unwrap();
        }
        let wait = rl.hit("k", 3, Duration::from_secs(60)).unwrap_err();
        assert!(wait <= Duration::from_secs(60) && wait > Duration::from_secs(50));
        rl.hit("other", 3, Duration::from_secs(60)).unwrap();
    }

    #[test]
    fn the_window_reopens() {
        let rl = RateLimiter::default();
        rl.hit("k", 1, Duration::from_millis(20)).unwrap();
        assert!(rl.hit("k", 1, Duration::from_millis(20)).is_err());
        std::thread::sleep(Duration::from_millis(25));
        rl.hit("k", 1, Duration::from_millis(20)).unwrap();
    }

    #[test]
    fn check_does_not_count() {
        let rl = RateLimiter::default();
        for _ in 0..5 {
            rl.check("k", 2).unwrap();
        }
        rl.hit("k", 2, Duration::from_secs(60)).unwrap();
        rl.hit("k", 2, Duration::from_secs(60)).unwrap();
        assert!(rl.check("k", 2).is_err());
    }

    #[test]
    fn expired_windows_are_swept_at_most_once_a_minute() {
        let rl = RateLimiter::default();
        for i in 0..100 {
            rl.hit(&format!("k{i}"), 5, Duration::from_millis(1))
                .unwrap();
        }
        std::thread::sleep(Duration::from_millis(5));
        rl.hit("fresh", 5, Duration::from_secs(60)).unwrap();
        assert_eq!(rl.len(), 101, "no sweep before a minute has passed");
        rl.force_sweep_due();
        rl.hit("fresh", 5, Duration::from_secs(60)).unwrap();
        assert_eq!(rl.len(), 1, "expired windows gone after the sweep");
    }
}
