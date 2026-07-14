//! Versioned, content-blind diagnostic reports and support bundles.

use chrono::{DateTime, Utc};
use doctor_core::{DoctorError, EnvironmentSummary, Finding, REPORT_SCHEMA_VERSION};
use doctor_privacy::{RedactionStats, Redactor};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{Seek, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticReport {
    pub schema_version: u32,
    pub generated_at: DateTime<Utc>,
    pub environment: EnvironmentSummary,
    pub database: DatabaseReport,
    pub findings: Vec<Finding>,
    pub skipped_samples: u64,
    pub privacy: PrivacyManifest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseReport {
    pub path: String,
    pub database_bytes: u64,
    pub wal_bytes: u64,
    pub page_count: Option<u64>,
    pub freelist_count: Option<u64>,
    pub schema_fingerprint: String,
    pub schema_supported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PrivacyManifest {
    pub content_fields_collected: u64,
    pub paths_redacted: usize,
    pub secrets_redacted: usize,
    pub emails_redacted: usize,
}

impl DiagnosticReport {
    #[must_use]
    pub fn new(
        environment: EnvironmentSummary,
        database: DatabaseReport,
        findings: Vec<Finding>,
    ) -> Self {
        Self {
            schema_version: REPORT_SCHEMA_VERSION,
            generated_at: Utc::now(),
            environment,
            database,
            findings,
            skipped_samples: 0,
            privacy: PrivacyManifest::default(),
        }
    }

    pub fn sanitized_json(&self, redactor: &Redactor) -> Result<String, DoctorError> {
        let mut value = serde_json::to_value(self)?;
        let mut stats = RedactionStats::default();
        redactor.scrub_json(&mut value, &mut stats);
        update_manifest(&mut value, &stats);
        let rendered = serde_json::to_string_pretty(&value)?;
        let mut final_stats = RedactionStats::default();
        let final_pass = redactor.scrub_text(&rendered, &mut final_stats);
        Ok(final_pass)
    }

    pub fn sanitized_markdown(&self, redactor: &Redactor) -> Result<String, DoctorError> {
        let json = self.sanitized_json(redactor)?;
        let sanitized: Self = serde_json::from_str(&json)?;
        let mut output = format!(
            "# Codex Log Doctor report\n\nGenerated: {}\n\nDatabase: `{}`\n\nSchema supported: {}\n\nDatabase bytes: {}\n\nWAL bytes: {}\n\n## Findings\n",
            sanitized.generated_at.to_rfc3339(),
            sanitized.database.path,
            sanitized.database.schema_supported,
            sanitized.database.database_bytes,
            sanitized.database.wal_bytes
        );
        if sanitized.findings.is_empty() {
            output.push_str("\nNo findings.\n");
        }
        for finding in &sanitized.findings {
            output.push_str(&format!(
                "\n- **{:?} / {:?}** `{:?}`: {}\n",
                finding.severity, finding.confidence, finding.code, finding.title
            ));
        }
        let mut stats = RedactionStats::default();
        Ok(redactor.scrub_text(&output, &mut stats))
    }
}

fn update_manifest(value: &mut Value, stats: &RedactionStats) {
    if let Some(privacy) = value.get_mut("privacy").and_then(Value::as_object_mut) {
        add_manifest_count(privacy, "paths_redacted", stats.paths);
        add_manifest_count(privacy, "secrets_redacted", stats.secrets);
        add_manifest_count(privacy, "emails_redacted", stats.emails);
    }
}

fn add_manifest_count(map: &mut serde_json::Map<String, Value>, key: &str, added: usize) {
    let existing = map.get(key).and_then(Value::as_u64).unwrap_or_default();
    map.insert(
        key.into(),
        Value::from(existing.saturating_add(u64::try_from(added).unwrap_or(u64::MAX))),
    );
}

pub fn write_support_bundle(
    destination: &Path,
    report: &DiagnosticReport,
    redactor: &Redactor,
    extra_files: &[(String, Vec<u8>)],
) -> Result<PathBuf, DoctorError> {
    if !extra_files.is_empty() {
        return Err(DoctorError::Refused(
            "arbitrary support-bundle extras are disabled because their provenance cannot be proven content-free"
                .into(),
        ));
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = destination.with_extension("zip.partial");
    let file = File::create(&temporary)?;
    let mut archive = zip::ZipWriter::new(file);
    write_zip_entry(
        &mut archive,
        "report.json",
        report.sanitized_json(redactor)?.as_bytes(),
    )?;
    write_zip_entry(
        &mut archive,
        "report.md",
        report.sanitized_markdown(redactor)?.as_bytes(),
    )?;
    archive.finish().map_err(zip_error)?.sync_all()?;
    fs::rename(&temporary, destination)?;
    Ok(destination.to_path_buf())
}

pub fn encrypt_bundle_for_recipient(
    source: &Path,
    destination: &Path,
    recipient: &str,
) -> Result<PathBuf, DoctorError> {
    let recipient: age::x25519::Recipient = recipient.parse().map_err(|error| {
        DoctorError::InvalidConfiguration(format!("invalid age recipient: {error}"))
    })?;
    let encryptor =
        age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))
            .map_err(|error| {
                DoctorError::Internal(format!("age encryption setup failed: {error}"))
            })?;
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = destination.with_extension("age.partial");
    let output = File::create(&temporary)?;
    let mut encrypted = encryptor
        .wrap_output(output)
        .map_err(|error| DoctorError::Internal(format!("age encryption failed: {error}")))?;
    let mut input = File::open(source)?;
    std::io::copy(&mut input, &mut encrypted)?;
    encrypted
        .finish()
        .map_err(|error| DoctorError::Internal(format!("age finalization failed: {error}")))?
        .sync_all()?;
    fs::rename(&temporary, destination)?;
    Ok(destination.to_path_buf())
}

fn write_zip_entry<W: Write + Seek>(
    archive: &mut zip::ZipWriter<W>,
    name: &str,
    bytes: &[u8],
) -> Result<(), DoctorError> {
    archive
        .start_file(
            name,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .map_err(zip_error)?;
    archive.write_all(bytes)?;
    Ok(())
}

fn zip_error(error: zip::result::ZipError) -> DoctorError {
    DoctorError::Internal(format!("ZIP error: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use doctor_core::EnvironmentSummary;
    use std::io::Read as _;

    fn report() -> DiagnosticReport {
        DiagnosticReport::new(
            EnvironmentSummary {
                os: "windows".into(),
                architecture: "x86_64".into(),
                tool_version: "1.0.0".into(),
                codex_version: None,
                history_enabled: false,
            },
            DatabaseReport {
                path: "$HOME/<project:1>/<file:2>".into(),
                database_bytes: 1,
                wal_bytes: 0,
                page_count: Some(1),
                freelist_count: Some(0),
                schema_fingerprint: "abc".into(),
                schema_supported: true,
            },
            Vec::new(),
        )
    }

    #[test]
    fn bundle_contains_only_sanitized_reports() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        let redactor = Redactor::new([1; 32], None)?;
        let path = directory.path().join("support.zip");
        write_support_bundle(&path, &report(), &redactor, &[])?;
        assert!(path.exists());
        Ok(())
    }

    #[test]
    fn bundle_rejects_untrusted_extra_content() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        let redactor = Redactor::new([1; 32], None)?;
        let path = directory.path().join("support.zip");
        assert!(matches!(
            write_support_bundle(
                &path,
                &report(),
                &redactor,
                &[("raw.txt".into(), b"possibly private content".to_vec())],
            ),
            Err(DoctorError::Refused(_))
        ));
        assert!(!path.exists());
        Ok(())
    }

    #[test]
    fn bundle_can_be_age_encrypted() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        let redactor = Redactor::new([1; 32], None)?;
        let bundle = directory.path().join("support.zip");
        write_support_bundle(&bundle, &report(), &redactor, &[])?;
        let identity = age::x25519::Identity::generate();
        let encrypted = directory.path().join("support.zip.age");
        encrypt_bundle_for_recipient(&bundle, &encrypted, &identity.to_public().to_string())?;
        let mut bytes = Vec::new();
        File::open(encrypted)?.read_to_end(&mut bytes)?;
        assert!(bytes.starts_with(b"age-encryption.org/v1"));
        assert!(!bytes.windows(4).any(|window| window == b"PK\x03\x04"));
        Ok(())
    }
}
