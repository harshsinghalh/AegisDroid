use std::fs;
use std::path::PathBuf;

use adb_fast::{AdbMessageHeader, find_nodes, parse_uiautomator_xml};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParityCase {
    case_id: String,
    #[serde(rename = "fn")]
    func: String,
    input: serde_json::Value,
    expected: serde_json::Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HeaderInput {
    command: String,
    arg0: u32,
    arg1: u32,
    payload_utf8: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HeaderExpected {
    command_hex: String,
    magic_hex: String,
    data_length: u32,
    data_check: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UiInput {
    xml: String,
    selector: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UiExpected {
    match_count: usize,
    first_text: String,
    first_bounds: [i32; 4],
    first_center: [i32; 2],
}

fn cases_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("rust")
        .join("parity")
        .join("adb-fast")
        .join("cases.jsonl")
}

#[test]
fn replay_adb_fast_parity_cases() -> Result<(), Box<dyn std::error::Error>> {
    let raw = fs::read_to_string(cases_path())?;
    let mut replayed = 0usize;

    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let case: ParityCase = serde_json::from_str(line)?;
        match case.func.as_str() {
            "adb_header_frame" => {
                let input: HeaderInput = serde_json::from_value(case.input)?;
                let expected: HeaderExpected = serde_json::from_value(case.expected)?;
                let tag: [u8; 4] = input.command.as_bytes().try_into()?;
                let cmd = u32::from_le_bytes(tag);
                let header = AdbMessageHeader::new(
                    cmd,
                    input.arg0,
                    input.arg1,
                    input.payload_utf8.as_bytes(),
                );
                let encoded = header.encode();
                let decoded = AdbMessageHeader::decode(&encoded, 1024 * 1024)?;
                decoded.verify_payload(input.payload_utf8.as_bytes())?;

                assert_eq!(
                    format!("0x{:08x}", decoded.command),
                    expected.command_hex,
                    "{}: command hex mismatch",
                    case.case_id
                );
                assert_eq!(
                    format!("0x{:08x}", decoded.magic),
                    expected.magic_hex,
                    "{}: magic hex mismatch",
                    case.case_id
                );
                assert_eq!(
                    decoded.data_length, expected.data_length,
                    "{}: data_length mismatch",
                    case.case_id
                );
                assert_eq!(
                    decoded.data_check, expected.data_check,
                    "{}: data_check mismatch",
                    case.case_id
                );
            }
            "uiautomator_parse_find" => {
                let input: UiInput = serde_json::from_value(case.input)?;
                let expected: UiExpected = serde_json::from_value(case.expected)?;
                let roots = parse_uiautomator_xml(&input.xml)?;
                let matches = find_nodes(&roots, &input.selector);
                assert_eq!(
                    matches.len(),
                    expected.match_count,
                    "{}: match count mismatch",
                    case.case_id
                );
                let first = matches[0];
                assert_eq!(
                    first.text, expected.first_text,
                    "{}: text mismatch",
                    case.case_id
                );
                assert_eq!(
                    first.bounds.as_array(),
                    expected.first_bounds,
                    "{}: bounds mismatch",
                    case.case_id
                );
                assert_eq!(
                    [first.bounds.center().0, first.bounds.center().1],
                    expected.first_center,
                    "{}: center mismatch",
                    case.case_id
                );
            }
            other => return Err(format!("unknown parity fn {other}").into()),
        }
        replayed += 1;
    }

    assert!(replayed >= 6, "expected at least 6 adb-fast parity cases");
    Ok(())
}
