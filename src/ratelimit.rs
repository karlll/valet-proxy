//! The per-client rate limit (F14, D9, D30): an in-memory token bucket per client.
//!
//! Each bucket holds up to `requests_per_minute` tokens and refills continuously at that
//! rate; every bucket starts full. A request takes one token at pipeline step 8, after
//! every other check passed. The current time is passed in, so tests need no clock.
//!
//! Inference and git each have a [`Limiter`] of their own (D49), so that one cannot use up
//! the other's requests.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

/// Slack for float rounding before rounding seconds up, so that exactly 60.0 s never
/// shows as 61.
const EPSILON: f64 = 1e-9;

/// Every client's bucket for one service, by client name.
pub struct Limiter {
    buckets: Mutex<HashMap<String, Bucket>>,
}

struct Bucket {
    tokens: f64,
    /// When `tokens` was last brought up to date; `None` until first used, which is
    /// the same as full.
    last: Option<Instant>,
    per_minute: u32,
}

/// Where a client stands, for `x-ratelimit-remaining` and `x-ratelimit-reset` (D9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    /// Whole tokens left.
    pub remaining: u32,
    /// Seconds until the bucket is full again (0 when it is).
    pub reset_s: u64,
}

/// The outcome of [`Limiter::take`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Allowed(State),
    /// No whole token left; `retry_after_s` (at least 1) is when the next one is.
    Limited {
        state: State,
        retry_after_s: u64,
    },
}

impl Bucket {
    fn cap(&self) -> f64 {
        f64::from(self.per_minute)
    }

    /// Refill for the time since the last update.
    fn refill(&mut self, now: Instant) {
        if let Some(last) = self.last {
            let elapsed = now.saturating_duration_since(last).as_secs_f64();
            self.tokens = (self.tokens + elapsed * self.cap() / 60.0).min(self.cap());
        }
        self.last = Some(now);
    }

    /// Seconds until the bucket holds `target` tokens, rounded up.
    fn seconds_until(&self, target: f64) -> u64 {
        let s = (target - self.tokens).max(0.0) * 60.0 / self.cap();
        (s - EPSILON).ceil().max(0.0) as u64
    }

    fn state(&self) -> State {
        State {
            remaining: (self.tokens + EPSILON).floor() as u32,
            reset_s: self.seconds_until(self.cap()),
        }
    }
}

impl Limiter {
    /// A full bucket for every client, given as name and requests per minute.
    pub fn new<'a>(rates: impl IntoIterator<Item = (&'a str, u32)>) -> Limiter {
        let buckets = rates
            .into_iter()
            .map(|(name, per_minute)| {
                let bucket = Bucket {
                    tokens: f64::from(per_minute),
                    last: None,
                    per_minute,
                };
                (name.to_owned(), bucket)
            })
            .collect();
        Limiter {
            buckets: Mutex::new(buckets),
        }
    }

    /// Take a token for `client` if one is there. An unknown client is refused (it
    /// cannot happen: only configured clients pass the token check).
    pub fn take(&self, client: &str, now: Instant) -> Verdict {
        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let Some(bucket) = buckets.get_mut(client) else {
            return Verdict::Limited {
                state: State {
                    remaining: 0,
                    reset_s: 60,
                },
                retry_after_s: 60,
            };
        };
        bucket.refill(now);
        if bucket.tokens + EPSILON >= 1.0 {
            bucket.tokens = (bucket.tokens - 1.0).max(0.0);
            Verdict::Allowed(bucket.state())
        } else {
            Verdict::Limited {
                state: bucket.state(),
                retry_after_s: bucket.seconds_until(1.0).max(1),
            }
        }
    }

    /// After a reload (D36): a remaining client keeps its bucket, its tokens capped at
    /// the new rate, and refills at the new rate from now on; a new client starts full;
    /// a removed client's bucket goes.
    pub fn reconfigure<'a>(&self, rates: impl IntoIterator<Item = (&'a str, u32)>) {
        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let mut old = std::mem::take(&mut *buckets);
        for (name, per_minute) in rates {
            let bucket = match old.remove(name) {
                // Used before: keep what is left.
                Some(b) if b.last.is_some() => Bucket {
                    tokens: b.tokens.min(f64::from(per_minute)),
                    last: b.last,
                    per_minute,
                },
                // Never used, or new: full at the new rate.
                _ => Bucket {
                    tokens: f64::from(per_minute),
                    last: None,
                    per_minute,
                },
            };
            buckets.insert(name.to_owned(), bucket);
        }
    }

    /// Where `client` stands, without taking a token. `None` for an unknown client.
    pub fn peek(&self, client: &str, now: Instant) -> Option<State> {
        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let bucket = buckets.get_mut(client)?;
        bucket.refill(now);
        Some(bucket.state())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn limiter(per_minute: u32) -> Limiter {
        Limiter::new([("a", per_minute), ("b", per_minute)])
    }

    fn allowed(v: Verdict) -> State {
        match v {
            Verdict::Allowed(s) => s,
            Verdict::Limited { .. } => panic!("limited: {v:?}"),
        }
    }

    #[test]
    fn a_full_bucket_of_60_allows_60_at_once_then_refuses() {
        let l = limiter(60);
        let t = Instant::now();
        for i in 0..60 {
            let s = allowed(l.take("a", t));
            assert_eq!(s.remaining, 59 - i);
        }
        assert_eq!(
            l.take("a", t),
            Verdict::Limited {
                state: State {
                    remaining: 0,
                    reset_s: 60
                },
                retry_after_s: 1
            }
        );
    }

    #[test]
    fn it_refills_continuously() {
        let l = limiter(60);
        let t = Instant::now();
        for _ in 0..60 {
            l.take("a", t);
        }
        assert_eq!(
            l.peek("a", t + Duration::from_secs(30)),
            Some(State {
                remaining: 30,
                reset_s: 30
            })
        );
        // Never above the capacity.
        assert_eq!(
            l.peek("a", t + Duration::from_secs(600)),
            Some(State {
                remaining: 60,
                reset_s: 0
            })
        );
    }

    #[test]
    fn reset_after_60_takes_is_60_seconds() {
        let l = limiter(60);
        let t = Instant::now();
        let mut last = None;
        for _ in 0..60 {
            last = Some(allowed(l.take("a", t)));
        }
        assert_eq!(
            last,
            Some(State {
                remaining: 0,
                reset_s: 60
            })
        );
    }

    #[test]
    fn buckets_of_two_clients_are_independent() {
        let l = limiter(2);
        let t = Instant::now();
        l.take("a", t);
        l.take("a", t);
        assert!(matches!(l.take("a", t), Verdict::Limited { .. }));
        assert_eq!(allowed(l.take("b", t)).remaining, 1);
    }

    #[test]
    fn retry_after_counts_to_the_next_whole_token() {
        // 5 per minute: one token every 12 s.
        let l = limiter(5);
        let t = Instant::now();
        for _ in 0..5 {
            l.take("a", t);
        }
        let Verdict::Limited { retry_after_s, .. } = l.take("a", t + Duration::from_secs(5)) else {
            panic!("not limited");
        };
        assert_eq!(retry_after_s, 7);
        assert_eq!(
            allowed(l.take("a", t + Duration::from_secs(12))).remaining,
            0
        );
    }

    #[test]
    fn peek_takes_nothing() {
        let l = limiter(3);
        let t = Instant::now();
        for _ in 0..10 {
            l.peek("a", t);
        }
        assert_eq!(allowed(l.take("a", t)).remaining, 2);
    }

    #[test]
    fn an_unknown_client_is_limited() {
        let l = limiter(3);
        assert!(matches!(
            l.take("nobody", Instant::now()),
            Verdict::Limited { .. }
        ));
        assert_eq!(l.peek("nobody", Instant::now()), None);
    }

    #[test]
    fn reconfigure_keeps_a_used_bucket_capped_at_a_lower_rate() {
        let l = limiter(10);
        let t = Instant::now();
        for _ in 0..3 {
            l.take("a", t);
        }
        // 7 left; at 20 per minute the count carries over.
        l.reconfigure([("a", 20), ("b", 10)]);
        assert_eq!(l.peek("a", t).unwrap().remaining, 7);
        // At 5 per minute it is capped at the new bucket size.
        l.reconfigure([("a", 5), ("b", 10)]);
        let s = l.peek("a", t).unwrap();
        assert_eq!(
            s,
            State {
                remaining: 5,
                reset_s: 0
            }
        );
        // And refills at the new rate: one token every 12 s.
        for _ in 0..5 {
            l.take("a", t);
        }
        assert!(matches!(l.take("a", t), Verdict::Limited { .. }));
        assert_eq!(
            allowed(l.take("a", t + Duration::from_secs(12))).remaining,
            0
        );
    }

    #[test]
    fn reconfigure_raises_an_unused_bucket_to_the_new_rate() {
        let l = limiter(10);
        l.reconfigure([("a", 30), ("b", 10)]);
        assert_eq!(allowed(l.take("a", Instant::now())).remaining, 29);
    }

    #[test]
    fn reconfigure_starts_a_new_client_full_and_forgets_a_removed_one() {
        let l = limiter(10);
        let t = Instant::now();
        l.take("b", t);
        l.reconfigure([("a", 10), ("c", 4)]);
        assert_eq!(
            l.peek("c", t),
            Some(State {
                remaining: 4,
                reset_s: 0
            })
        );
        assert_eq!(l.peek("b", t), None);
        assert!(matches!(l.take("b", t), Verdict::Limited { .. }));
    }
}
