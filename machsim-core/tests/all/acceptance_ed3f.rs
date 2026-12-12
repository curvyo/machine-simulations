//! Acceptance tests of spec ed3f part A, criterion 14 (stream format 3 decoding), written from the
//! spec's message list before reading the implementation. The server-side streams of the same spec are
//! in `machsim-server/tests/all/acceptance_ed3f.rs`, which also decodes every line it receives.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use machsim_core::stream::decode_server;

const TOOL_CHANGE_NONE: &str = r#"{"t":"ToolChange","at_ns":10000000000,"from":1,"to":2,"slot":null,"duration_ns":5000000000}"#;
const TOOL_CHANGE_SLOT: &str =
    r#"{"t":"ToolChange","at_ns":10000000000,"from":1,"to":2,"slot":2,"duration_ns":8000000000}"#;
const WARNING_UNKNOWN_TOOL: &str = r#"{"t":"Warning","at_ns":10000000000,"code":"unknown_tool","text":"tool 7 is not in the library, flat 6 mm is used"}"#;
const WARNING_NOT_IN_MAGAZINE: &str =
    r#"{"t":"Warning","at_ns":12000000000,"code":"not_in_magazine","text":"tool 9 is in no slot"}"#;

#[test]
fn c14_format_3_change_and_warning_lines_decode_one_line_each() {
    for line in [
        TOOL_CHANGE_NONE,
        TOOL_CHANGE_SLOT,
        WARNING_UNKNOWN_TOOL,
        WARNING_NOT_IN_MAGAZINE,
    ] {
        assert!(!line.contains('\n'));
        let decoded = decode_server(3, line);
        assert!(
            decoded.is_ok(),
            "{line} does not decode: {:?}",
            decoded.as_ref().err()
        );
        assert!(decoded.unwrap().is_some(), "{line} decodes to nothing");
    }
}

#[test]
fn c14_a_hello_of_format_1_or_2_fails_and_names_both_versions() {
    for version in [1, 2] {
        let line = format!(
            r#"{{"t":"Hello","format_version":{version},"source":"recorded","controls":[]}}"#
        );
        let result = decode_server(3, &line);
        let message = match result {
            Ok(_) => panic!("a format {version} Hello decoded at format 3"),
            Err(error) => error.to_string(),
        };
        assert!(
            message.contains('3'),
            "the supported version is named: {message}"
        );
        assert!(
            message.contains(&version.to_string()),
            "the found version is named: {message}"
        );
    }
}

#[test]
fn c14_broken_lines_fail_without_panic() {
    for line in [
        "not json at all",
        r#"{"t":"NoSuchMessage","at_ns":1}"#,
        r#"{"t":"ToolChange","at_ns":10000000000,"from":1}"#,
    ] {
        assert!(decode_server(3, line).is_err(), "{line} must not decode");
    }
}
