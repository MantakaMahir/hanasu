//! Hanasu Pro and Hanasu for Business licenses, checked offline.
//!
//! A key is `HANASU-<payload>.<signature>`, both base64url. `scripts/license.mjs` issues keys.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_compact::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

const PUBLIC_KEY: &str = "OUGQQ-BgH2-ryxQwuitn80zA6lUFn4HIzZ-ZAEuH9u4";
const MAX_LICENSE: usize = 1024;
/// How long Pro can be tried for free, in seconds.
pub const TRIAL: i64 = 14 * 24 * 60 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Plan {
    Pro,
    Business,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct License {
    pub plan: Plan,
    pub order: String,
    /// Unix time in seconds. A license without it never expires.
    pub expires: Option<i64>,
}

impl License {
    pub fn active(&self) -> bool {
        self.active_at(OffsetDateTime::now_utc().unix_timestamp())
    }

    fn active_at(&self, now: i64) -> bool {
        self.expires.is_none_or(|expires| now <= expires)
    }
}

/// Whether a trial begun at `started` is running. Turning the clock back doesn't extend it.
pub fn trial_active(started: i64, now: i64) -> bool {
    (started..started.saturating_add(TRIAL)).contains(&now)
}

/// Removes the line breaks and spaces that email apps add to a long key.
pub fn normalize(key: &str) -> String {
    key.split_whitespace().collect()
}

/// Reads a license that Hanasu signed. It may have expired; see `License::active`.
pub fn read(key: &str) -> Result<License, &'static str> {
    read_signed_by(PUBLIC_KEY, key)
}

fn read_signed_by(public_key: &str, key: &str) -> Result<License, &'static str> {
    let invalid = "That license key isn't valid. Copy the whole key from your email and try again.";
    (|| {
        let (payload, signature) = key
            .get(..MAX_LICENSE.min(key.len()))
            .filter(|part| part.len() == key.len())?
            .strip_prefix("HANASU-")?
            .split_once('.')?;
        let decode = |text| URL_SAFE_NO_PAD.decode(text).ok();
        let payload = decode(payload)?;
        let signature = Signature::from_slice(&decode(signature)?).ok()?;
        PublicKey::from_slice(&decode(public_key)?)
            .ok()?
            .verify(&payload, &signature)
            .ok()?;
        serde_json::from_slice(&payload).ok()
    })()
    .ok_or(invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Issued by scripts/license.mjs with a throwaway key.
    const TEST_KEY: &str = "r1VKNCdNoSpQKcGgpF1jOibwBAPf4uYoGR6S-BYvMcw";
    const PRO: &str = "HANASU-eyJwbGFuIjoicHJvIiwib3JkZXIiOiJ0ZXN0LTEifQ.3dJRjQ5rQ8R0w7_jro3FYlf2Oi-w3-aIS7eRZYbR129g-3eOvuO0sX7h8sVPVXiCqOePnGt7pDQkV9dZDhXGBA";
    const BUSINESS: &str = "HANASU-eyJwbGFuIjoiYnVzaW5lc3MiLCJvcmRlciI6InRlc3QtMiIsImV4cGlyZXMiOjE3OTg4NDc5OTl9.2z77o1jnK7xsgS__XgOekk53z-a5k5aI0EydzrIqJKSe9-MywjLyxDH9x-wtmiXbT6dADwUnUr6X5v_B3bbUDw";

    #[test]
    fn license_keys_from_the_issuing_script_verify() {
        let pro = read_signed_by(TEST_KEY, PRO).unwrap();
        assert_eq!((pro.plan, pro.order.as_str()), (Plan::Pro, "test-1"));
        assert!(pro.active_at(i64::MAX));

        let business = read_signed_by(TEST_KEY, BUSINESS).unwrap();
        assert_eq!(business.plan, Plan::Business);
        assert!(business.active_at(1_798_847_999));
        assert!(!business.active_at(1_798_848_000));
    }

    #[test]
    fn a_trial_lasts_fourteen_days() {
        let started = 1_798_700_000;
        assert!(trial_active(started, started));
        assert!(trial_active(started, started + TRIAL - 1));
        assert!(!trial_active(started, started + TRIAL));
        assert!(!trial_active(started, started - 1));
        assert!(!trial_active(i64::MAX, 0));
    }

    #[test]
    fn changed_or_foreign_license_keys_are_rejected() {
        // The signature belongs to the other license.
        let (payload, _) = PRO.split_once('.').unwrap();
        let (_, signature) = BUSINESS.split_once('.').unwrap();
        assert!(read_signed_by(TEST_KEY, &format!("{payload}.{signature}")).is_err());
        assert!(read(PRO).is_err(), "only the real signing key counts");
        for key in [
            "",
            "HANASU-",
            "HANASU-.",
            "HANASU-é.é",
            &"é".repeat(MAX_LICENSE),
        ] {
            assert!(read_signed_by(TEST_KEY, key).is_err());
        }
    }

    #[test]
    fn pasted_license_keys_lose_their_line_breaks() {
        let wrapped = format!(" {}\r\n{} \n", &PRO[..40], &PRO[40..]);
        assert_eq!(normalize(&wrapped), PRO);
    }
}
