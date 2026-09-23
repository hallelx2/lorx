//! Fixed-window rate limits, per key, in memory, per server process.
//!
//! A key is `<namespace>:<purpose>:<subject>`, e.g. `signin:ip:1.2.3.4` or
//! `signin:login:anna`. Its first two segments name its namespace, and every namespace has its
//! own map and its own cap, so junk in one (random logins, rotating IPv6 prefixes) can never
//! push out another (an account's lockout counter).
//!
//! Memory is bounded three ways: keys are capped in length (longer ones are hashed), each
//! namespace holds at most `MAX_KEYS_PER_NAMESPACE` live windows, and expired windows are swept
//! at most once a minute (and at most once a second for a namespace that is full).
//!
//! **What happens when a namespace is full is the caller's choice.** [`RateLimiter::hit`] fails
//! closed: the new key is refused until a window expires, because letting it through would switch
//! the limit off exactly when someone is flooding it (the account lockout, mail throttles, the
//! audit dedupe). [`RateLimiter::hit_or_pass`] fails open, for per-IP limits: refusing every new
//! address would turn a flood into an outage, and the per-account limits behind them still hold.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

/// Live windows per namespace at most.
const MAX_KEYS_PER_NAMESPACE: usize = 100_000;
/// Keys longer than this are replaced by their hash.
const MAX_KEY_LEN: usize = 96;

fn bounded(key: &str) -> std::borrow::Cow<'_, str> {
    if key.len() <= MAX_KEY_LEN {
        return key.into();
    }
    use sha2::Digest;
    let (prefix, _) = key.split_at(
        key.char_indices()
            .take_while(|(i, _)| *i < 32)
            .last()
            .map_or(0, |(i, c)| i + c.len_utf8()),
    );
    format!(
        "{prefix}#{}",
        hex::encode(sha2::Sha256::digest(key.as_bytes()))
    )
    .into()
}

/// The first two `:`-separated segments of a key.
fn namespace(key: &str) -> &str {
    let mut ends = key.match_indices(':').map(|(i, _)| i);
    match (ends.next(), ends.next()) {
        (Some(_), Some(second)) => &key[..second],
        _ => key,
    }
}

struct Window {
    start: Instant,
    len: Duration,
    count: u32,
}

impl Window {
    fn live(&self, now: Instant) -> bool {
        now.duration_since(self.start) < self.len
    }

    fn remaining(&self, now: Instant) -> Duration {
        self.len.saturating_sub(now.duration_since(self.start))
    }
}

#[derive(Default)]
struct Namespace {
    windows: HashMap<String, Window>,
    last_full_sweep: Option<Instant>,
}

pub struct RateLimiter {
    inner: Mutex<Inner>,
    cap: usize,
}

struct Inner {
    namespaces: HashMap<String, Namespace>,
    last_sweep: Instant,
}

#[derive(Clone, Copy, PartialEq)]
enum WhenFull {
    Refuse,
    Pass,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::with_cap(MAX_KEYS_PER_NAMESPACE)
    }
}

impl RateLimiter {
    fn with_cap(cap: usize) -> Self {
        Self {
            inner: Mutex::new(Inner {
                namespaces: HashMap::new(),
                last_sweep: Instant::now(),
            }),
            cap,
        }
    }

    fn inner(&self, now: Instant) -> std::sync::MutexGuard<'_, Inner> {
        let mut inner = self.inner.lock().expect("rate limiter lock");
        if now.duration_since(inner.last_sweep) >= Duration::from_secs(60) {
            for ns in inner.namespaces.values_mut() {
                ns.windows.retain(|_, w| w.live(now));
            }
            inner.namespaces.retain(|_, ns| !ns.windows.is_empty());
            inner.last_sweep = now;
        }
        inner
    }

    /// Counts one hit on `key`. Errs with the time until the window reopens once `max` hits
    /// happened within `window`. If the key's namespace is full, a new key is refused too (with
    /// the time until the soonest window there expires).
    pub fn hit(&self, key: &str, max: u32, window: Duration) -> Result<(), Duration> {
        self.count(key, max, window, WhenFull::Refuse)
    }

    /// As [`hit`](Self::hit), but a new key in a full namespace is let through untracked.
    pub fn hit_or_pass(&self, key: &str, max: u32, window: Duration) -> Result<(), Duration> {
        self.count(key, max, window, WhenFull::Pass)
    }

    fn count(
        &self,
        key: &str,
        max: u32,
        window: Duration,
        when_full: WhenFull,
    ) -> Result<(), Duration> {
        let key = bounded(key);
        let now = Instant::now();
        let cap = self.cap;
        let mut inner = self.inner(now);
        let ns = inner
            .namespaces
            .entry(namespace(&key).to_owned())
            .or_default();
        if !ns.windows.contains_key(key.as_ref()) && ns.windows.len() >= cap {
            // Full: sweep this namespace now, but at most once a second, so a flood does not
            // turn every request into a scan.
            if ns
                .last_full_sweep
                .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1))
            {
                ns.windows.retain(|_, w| w.live(now));
                ns.last_full_sweep = Some(now);
            }
            if ns.windows.len() >= cap {
                let ns_name = namespace(&key);
                return match when_full {
                    WhenFull::Pass => {
                        tracing::warn!(
                            namespace = ns_name,
                            "rate limiter namespace full; request let through untracked"
                        );
                        Ok(())
                    }
                    WhenFull::Refuse => {
                        tracing::error!(
                            namespace = ns_name,
                            "rate limiter namespace full; request refused"
                        );
                        let soonest = ns
                            .windows
                            .values()
                            .map(|w| w.remaining(now))
                            .min()
                            .unwrap_or(window);
                        Err(soonest.max(Duration::from_secs(1)))
                    }
                };
            }
        }
        let w = ns.windows.entry(key.into_owned()).or_insert(Window {
            start: now,
            len: window,
            count: 0,
        });
        if !w.live(now) {
            *w = Window {
                start: now,
                len: window,
                count: 0,
            };
        }
        if w.count >= max {
            return Err(w.remaining(now));
        }
        w.count += 1;
        Ok(())
    }

    /// Whether `key` is over its limit, without counting a hit.
    pub fn check(&self, key: &str, max: u32) -> Result<(), Duration> {
        let key = bounded(key);
        let now = Instant::now();
        let inner = self.inner(now);
        match inner
            .namespaces
            .get(namespace(&key))
            .and_then(|ns| ns.windows.get(key.as_ref()))
        {
            Some(w) if w.live(now) && w.count >= max => Err(w.remaining(now)),
            _ => Ok(()),
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.inner
            .lock()
            .unwrap()
            .namespaces
            .values()
            .map(|n| n.windows.len())
            .sum()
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
    fn long_keys_are_bounded_and_still_distinct() {
        let rl = RateLimiter::default();
        let a = format!("signin:login:{}", "a".repeat(10_000));
        let b = format!("signin:login:{}b", "a".repeat(9_999));
        rl.hit(&a, 1, Duration::from_secs(60)).unwrap();
        assert!(rl.hit(&a, 1, Duration::from_secs(60)).is_err());
        rl.hit(&b, 1, Duration::from_secs(60)).unwrap();
        assert!(
            rl.inner
                .lock()
                .unwrap()
                .namespaces
                .values()
                .flat_map(|n| n.windows.keys())
                .all(|k| k.len() <= 32 + 1 + 64)
        );
    }

    #[test]
    fn namespaces_are_the_first_two_segments() {
        assert_eq!(namespace("signin:ip:2001:db8::/64"), "signin:ip");
        assert_eq!(namespace("signin:login:anna"), "signin:login");
        assert_eq!(namespace("odd"), "odd");
    }

    #[test]
    fn a_full_namespace_refuses_new_keys_but_keeps_counting_old_ones() {
        let rl = RateLimiter::with_cap(3);
        for i in 0..3 {
            rl.hit(&format!("signin:login:k{i}"), 1, Duration::from_secs(60))
                .unwrap();
        }
        let wait = rl
            .hit("signin:login:target", 1, Duration::from_secs(60))
            .unwrap_err();
        assert!(
            wait > Duration::from_secs(50),
            "refused until a window frees up"
        );
        assert!(
            rl.hit("signin:login:k0", 1, Duration::from_secs(60))
                .is_err(),
            "still counted"
        );
        // Other namespaces are untouched by the flood.
        rl.hit("signin:acct:anna", 1, Duration::from_secs(60))
            .unwrap();
        // Lenient callers pass untracked.
        for _ in 0..3 {
            rl.hit_or_pass("signin:login:other", 1, Duration::from_secs(60))
                .unwrap();
        }
        assert_eq!(rl.len(), 4);
    }

    #[test]
    fn a_full_namespace_frees_up_as_windows_expire() {
        let rl = RateLimiter::with_cap(2);
        rl.hit("a:b:1", 1, Duration::from_millis(10)).unwrap();
        rl.hit("a:b:2", 1, Duration::from_millis(10)).unwrap();
        std::thread::sleep(Duration::from_millis(15));
        rl.hit("a:b:3", 1, Duration::from_secs(60)).unwrap();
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
