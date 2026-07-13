//! Report-scoped pseudonymization and defense-in-depth secret scanning.

use doctor_core::DoctorError;
use rand::RngCore;
use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedactionStats {
    pub paths: usize,
    pub secrets: usize,
    pub emails: usize,
}

#[derive(Debug, Clone)]
pub struct Redactor {
    salt: [u8; 32],
    home: Option<PathBuf>,
    patterns: Vec<(Regex, &'static str)>,
    path_patterns: Vec<Regex>,
}

impl Redactor {
    pub fn random(home: Option<PathBuf>) -> Result<Self, DoctorError> {
        let mut salt = [0_u8; 32];
        rand::rng().fill_bytes(&mut salt);
        Self::new(salt, home)
    }

    pub fn new(salt: [u8; 32], home: Option<PathBuf>) -> Result<Self, DoctorError> {
        let specifications = [
            (r"AKIA[0-9A-Z]{16}", "<redacted:aws-key>"),
            (r"gh[pousr]_[A-Za-z0-9_]{20,}", "<redacted:github-token>"),
            (r"sk-(?:proj-)?[A-Za-z0-9_-]{20,}", "<redacted:api-key>"),
            (r"sk-ant-[A-Za-z0-9_-]{20,}", "<redacted:api-key>"),
            (
                r"(?i)bearer\s+[A-Za-z0-9._~+/=-]{12,}",
                "Bearer <redacted:token>",
            ),
            (
                r"eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
                "<redacted:jwt>",
            ),
            (
                r"-----BEGIN [A-Z ]*PRIVATE KEY-----",
                "<redacted:private-key>",
            ),
            (
                r#"(?i)(?:postgres|mysql|mongodb(?:\+srv)?|redis)://[^\s\"']+"#,
                "<redacted:database-url>",
            ),
        ];
        let mut patterns = Vec::with_capacity(specifications.len());
        for (pattern, replacement) in specifications {
            patterns.push((
                Regex::new(pattern).map_err(|error| DoctorError::Internal(error.to_string()))?,
                replacement,
            ));
        }
        let path_patterns = [
            r#"(?i)\b[A-Z]:[\\/](?:[^\s\"'<>|]+[\\/]?)+"#,
            r#"/(?:home|Users)/[^\s\"'<>]+"#,
            r#"\\\\[^\s\"'<>]+"#,
        ]
        .into_iter()
        .map(Regex::new)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| DoctorError::Internal(error.to_string()))?;
        Ok(Self {
            salt,
            home,
            patterns,
            path_patterns,
        })
    }

    #[must_use]
    pub fn pseudonym(&self, namespace: &str, value: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.salt);
        hasher.update(namespace.as_bytes());
        hasher.update([0]);
        hasher.update(value.as_bytes());
        hex::encode(hasher.finalize())[..12].to_owned()
    }

    #[must_use]
    pub fn redact_path(&self, path: &Path) -> String {
        let file = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("file");
        let project = path
            .parent()
            .and_then(Path::file_name)
            .and_then(|value| value.to_str())
            .unwrap_or("project");
        let prefix = self
            .home
            .as_ref()
            .and_then(|home| path.strip_prefix(home).ok())
            .map_or("$PATH", |_| "$HOME");
        format!(
            "{prefix}/<project:{}>/<file:{}>",
            self.pseudonym("project", project),
            self.pseudonym("file", file)
        )
    }

    pub fn scrub_text(&self, input: &str, stats: &mut RedactionStats) -> String {
        let mut output = input.to_owned();
        for (pattern, replacement) in &self.patterns {
            let count = pattern.find_iter(&output).count();
            if count > 0 {
                stats.secrets = stats.secrets.saturating_add(count);
                output = pattern.replace_all(&output, *replacement).into_owned();
            }
        }

        for pattern in &self.path_patterns {
            let count = pattern.find_iter(&output).count();
            if count > 0 {
                stats.paths = stats.paths.saturating_add(count);
                output = pattern
                    .replace_all(&output, "$PATH/<redacted>")
                    .into_owned();
            }
        }

        if let Ok(email) = Regex::new(r"(?i)\b[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}\b") {
            let count = email.find_iter(&output).count();
            stats.emails = stats.emails.saturating_add(count);
            output = email.replace_all(&output, "<redacted:email>").into_owned();
        }
        output
    }

    pub fn scrub_json(&self, value: &mut Value, stats: &mut RedactionStats) {
        match value {
            Value::String(text) => *text = self.scrub_text(text, stats),
            Value::Array(values) => {
                for item in values {
                    self.scrub_json(item, stats);
                }
            }
            Value::Object(map) => {
                for (key, item) in map {
                    if is_content_key(key) {
                        *item = Value::String("<redacted:prohibited-content>".into());
                        stats.secrets = stats.secrets.saturating_add(1);
                    } else {
                        self.scrub_json(item, stats);
                    }
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
}

fn is_content_key(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "prompt"
            | "command"
            | "body"
            | "feedback_log_body"
            | "query"
            | "env"
            | "token"
            | "contents"
            | "content"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn redactor() -> Result<Redactor, DoctorError> {
        Redactor::new([7; 32], Some(PathBuf::from("C:/Users/alice")))
    }

    #[test]
    fn report_salt_is_stable_but_namespaced() -> Result<(), DoctorError> {
        let redactor = redactor()?;
        assert_eq!(
            redactor.pseudonym("file", "a"),
            redactor.pseudonym("file", "a")
        );
        assert_ne!(
            redactor.pseudonym("file", "a"),
            redactor.pseudonym("project", "a")
        );
        Ok(())
    }

    #[test]
    fn strips_prohibited_fields_and_secrets() -> Result<(), DoctorError> {
        let redactor = redactor()?;
        // Construct the public test canary at runtime so repository secret
        // scanners do not mistake a complete token-shaped literal for a live
        // credential.
        let synthetic_github_token = format!("ghp_{}{}", "abcdefghijklmnop", "qrstuvwxyz1234");
        let mut value = json!({
            "prompt": "do a private thing",
            "nested": {"token": synthetic_github_token},
            "safe": "alice@example.com"
        });
        let mut stats = RedactionStats::default();
        redactor.scrub_json(&mut value, &mut stats);
        let rendered = serde_json::to_string(&value)?;
        assert!(!rendered.contains("private thing"));
        assert!(!rendered.contains("abcdefghijklmnopqrstuvwxyz"));
        assert!(!rendered.contains("alice@example.com"));
        assert!(stats.secrets >= 2);
        Ok(())
    }

    #[test]
    fn path_never_contains_username_or_project() -> Result<(), DoctorError> {
        let rendered =
            redactor()?.redact_path(Path::new("C:/Users/alice/secret-project/logs.sqlite"));
        assert!(!rendered.contains("alice"));
        assert!(!rendered.contains("secret-project"));
        assert!(rendered.starts_with("$HOME/"));
        Ok(())
    }

    #[test]
    fn final_scanner_removes_windows_and_unix_home_paths() -> Result<(), DoctorError> {
        let redactor = redactor()?;
        let mut stats = RedactionStats::default();
        let output = redactor.scrub_text(
            "C:\\Users\\alice\\secret\\logs.sqlite /home/bob/project/logs.sqlite",
            &mut stats,
        );
        assert!(!output.contains("alice"));
        assert!(!output.contains("bob"));
        assert_eq!(stats.paths, 2);
        Ok(())
    }
}
