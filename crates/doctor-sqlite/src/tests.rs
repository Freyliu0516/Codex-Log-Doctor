use super::*;

fn fixture() -> Result<(tempfile::TempDir, PathBuf), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("logs_2.sqlite");
    let connection = Connection::open(&path)?;
    create_canonical_codex_schema(&connection)?;
    connection.execute(
        "INSERT INTO logs(ts,ts_nanos,level,target,feedback_log_body,thread_id,process_uuid,estimated_bytes)\n\
         VALUES(?1,0,'TRACE','codex_api::stream',?2,NULL,'process',900)",
        params![1_i64, "PROMPT SECRET MUST NEVER BE READ"],
    )?;
    drop(connection);
    Ok((directory, path))
}

#[test]
fn safe_reader_reads_metadata_without_body() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, path) = fixture()?;
    let sample =
        SafeReader::new(path).sample(&SupportedSchemaRegistry::with_builtin_codex_schemas())?;
    assert!(sample.schema_supported);
    assert_eq!(sample.recent_rows.len(), 1);
    let json = serde_json::to_string(&sample)?;
    assert!(!json.contains("PROMPT SECRET"));
    assert!(json.contains("codex_api::stream"));
    Ok(())
}

#[test]
fn fingerprint_is_deterministic() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, path) = fixture()?;
    let connection = open_read_only(&path, Duration::from_millis(50))?;
    assert_eq!(
        schema_fingerprint(&connection)?,
        schema_fingerprint(&connection)?
    );
    Ok(())
}

#[test]
fn unknown_trigger_makes_schema_unsupported() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, path) = fixture()?;
    let connection = Connection::open(&path)?;
    connection.execute_batch(
        "CREATE TRIGGER unknown_trigger BEFORE INSERT ON logs BEGIN SELECT RAISE(IGNORE); END;",
    )?;
    drop(connection);
    let sample =
        SafeReader::new(path).sample(&SupportedSchemaRegistry::with_builtin_codex_schemas())?;
    assert!(!sample.schema_supported);
    Ok(())
}

#[test]
fn doctor_guard_is_removed_from_base_fingerprint() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, path) = fixture()?;
    let before = {
        let connection = open_read_only(&path, Duration::from_millis(50))?;
        schema_fingerprint(&connection)?
    };
    let connection = Connection::open(&path)?;
    connection.execute_batch(GUARD_DROP_TRACE_SQL)?;
    drop(connection);
    let connection = open_read_only(&path, Duration::from_millis(50))?;
    let after = schema_fingerprint(&connection)?;
    assert_ne!(before.digest, after.digest);
    assert_eq!(before.digest, after.without_doctor_guard);
    Ok(())
}

#[test]
fn doctor_prefixed_unknown_trigger_fails_closed() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, path) = fixture()?;
    let connection = Connection::open(&path)?;
    connection.execute_batch(
        "CREATE TRIGGER codex_log_doctor_unreviewed BEFORE INSERT ON logs \
         BEGIN SELECT RAISE(IGNORE); END;",
    )?;
    drop(connection);
    let sample =
        SafeReader::new(path).sample(&SupportedSchemaRegistry::with_builtin_codex_schemas())?;
    assert!(!sample.schema_supported);
    Ok(())
}

#[test]
fn sqlite_uri_is_explicitly_read_only() -> Result<(), Box<dyn std::error::Error>> {
    let (directory, path) = fixture()?;
    let uri = sqlite_read_only_uri(&path)?;
    assert!(uri.starts_with("file:"));
    assert!(uri.ends_with("?mode=ro"));
    let connection = open_read_only(&path, Duration::from_millis(50))?;
    assert!(connection.execute("DELETE FROM logs", []).is_err());
    drop(connection);

    let spaced = directory.path().join("logs copy.sqlite");
    fs::copy(path, &spaced)?;
    assert!(sqlite_read_only_uri(&spaced)?.contains("%20"));
    open_read_only(&spaced, Duration::from_millis(50))?;
    Ok(())
}
