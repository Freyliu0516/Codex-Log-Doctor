#![no_main]

use doctor_privacy::{RedactionStats, Redactor};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(mut value) = serde_json::from_slice(data)
        && let Ok(redactor) = Redactor::new([0; 32], None)
    {
        redactor.scrub_json(&mut value, &mut RedactionStats::default());
        let _ = serde_json::to_vec(&value);
    }
});
