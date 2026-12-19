//! The web password is stored as an Argon2id hash.
//!
//! An existing install still has the password in `WEB_PASSWORD` as text.
//! That value keeps working. The next successful sign-in, or the next time
//! the password is saved, replaces it with the hash and does not change the
//! username or any other setting.

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use argon2::password_hash::SaltString;
use argon2::password_hash::rand_core::OsRng;

pub fn is_hash(value: &str) -> bool {
    value.starts_with("$argon2")
}

pub fn hash_password(password: &str) -> Option<String> {
    if password.is_empty() {
        return None;
    }
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .ok()
        .map(|hash| hash.to_string())
}

pub fn verify_password(stored: &str, presented: &str) -> bool {
    if is_hash(stored) {
        let Ok(parsed) = PasswordHash::new(stored) else {
            return false;
        };
        return Argon2::default().verify_password(presented.as_bytes(), &parsed).is_ok();
    }
    constant_time_eq(presented.as_bytes(), stored.as_bytes())
}

/// Replace a plaintext `WEB_PASSWORD` in a settings body with its hash.
/// A value that is already a hash, or empty, is left alone.
pub fn hash_password_field(value: &str) -> Option<String> {
    if value.is_empty() || is_hash(value) {
        return None;
    }
    hash_password(value)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut result = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        result |= x ^ y;
    }
    result == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hash_matches_the_password_and_not_a_different_one() {
        let hashed = hash_password("correct horse").unwrap();
        assert!(is_hash(&hashed));
        assert!(verify_password(&hashed, "correct horse"));
        assert!(!verify_password(&hashed, "wrong"));
        assert!(verify_password("still-plain", "still-plain"));
        assert!(!verify_password("still-plain", "other"));
        assert!(hash_password_field("still-plain").is_some_and(|h| is_hash(&h)));
        assert!(hash_password_field(&hashed).is_none());
        assert!(hash_password_field("").is_none());
    }
}
