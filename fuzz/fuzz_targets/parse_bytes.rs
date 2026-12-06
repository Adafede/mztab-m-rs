//! `parse_bytes` never panics, every finding points to a valid line/column,
//! and valid UTF-8 inputs match `mztab_m::parse`.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mztab_m::Location;

fuzz_target!(|data: &[u8]| {
    let parsed = mztab_m::parse_bytes(data);
    let line_bytes = data.strip_suffix(b"\n").unwrap_or(data);
    let line_lens: Vec<usize> = if line_bytes.is_empty() {
        vec![0]
    } else {
        line_bytes.split(|&b| b == b'\n').map(<[u8]>::len).collect()
    };
    for finding in &parsed.findings {
        let Location::Text { line, column, .. } = finding.location else {
            panic!("reader finding without a text location: {finding}");
        };
        assert!(
            line >= 1 && line as usize <= line_lens.len(),
            "finding outside the input: {finding}"
        );
        let line_len = line_lens.get(line as usize - 1).copied().unwrap_or(0);
        assert!(
            column >= 1 && column as usize <= line_len + 1,
            "column out of bounds for line length {line_len}: {finding}"
        );
        let _ = finding.to_string();
    }
    if let Ok(text) = core::str::from_utf8(data) {
        assert!(mztab_m::parse(text) == parsed, "parse != parse_bytes");
    }
});
