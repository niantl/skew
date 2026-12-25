//! Keeps secrets out of everything Skew writes (section 20.6 of the plan).

use serde_json::Value;

pub const REDACTED: &str = "[redacted]";

/// Parts of field names whose values are never written.
const SENSITIVE: [&str; 6] = [
    "password",
    "secret",
    "token",
    "key",
    "authorization",
    "cookie",
];

pub fn is_sensitive(field: &str) -> bool {
    let field = field.to_lowercase();
    SENSITIVE.iter().any(|word| field.contains(word))
}

/// Replaces sensitive fields and every occurrence of a secret. Returns how many places it changed.
pub fn redact(value: &mut Value, secrets: &[String]) -> usize {
    match value {
        Value::Object(fields) => fields
            .iter_mut()
            .map(|(name, v)| match is_sensitive(name) {
                true => {
                    *v = REDACTED.into();
                    1
                }
                false => redact(v, secrets),
            })
            .sum(),
        Value::Array(items) => items.iter_mut().map(|v| redact(v, secrets)).sum(),
        Value::String(text) => {
            let clean = redact_text(text, secrets);
            let changed = clean != *text;
            *text = clean;
            changed.into()
        }
        Value::Number(n) if secrets.contains(&n.to_string()) => {
            *value = REDACTED.into();
            1
        }
        _ => 0,
    }
}

pub fn redact_text(text: &str, secrets: &[String]) -> String {
    let mut text = text.to_string();
    for secret in secrets.iter().filter(|s| !s.is_empty()) {
        // JSON inside a text body, and paths, hold the secret in an escaped form.
        let json = Value::from(secret.as_str()).to_string();
        for form in [
            secret.as_str(),
            json.trim_matches('"'),
            &crate::run::http::encode(secret),
        ] {
            text = text.replace(form, REDACTED);
        }
    }
    text
}
