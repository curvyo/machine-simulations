//! Spec 95sn criterion 20: the format 7 messages round-trip as one line each, and a format 6 `Hello` fails naming both.

use machsim_core::Machine;
use machsim_core::catalog::Catalog;
use machsim_core::playback::Playback;
use machsim_core::stream::{ServerMessage, decode_server, encode_server};

fn round_trip(message: &ServerMessage) {
    let line = encode_server(message);
    assert!(!line.contains('\n'));
    assert_eq!(&decode_server(1, &line).unwrap().unwrap(), message);
}

#[test]
fn c20_catalog_and_hello_with_and_without_machine_facts_round_trip() {
    let catalog = Catalog::load().unwrap();
    let message = catalog.message().unwrap();
    round_trip(&message);
    let mut hello = Playback::live(Machine::generic_3axis()).hello();
    let ServerMessage::Hello { machine_facts, .. } = &hello else {
        panic!()
    };
    assert_eq!(machine_facts, &None);
    assert!(encode_server(&hello).contains(r#""machine_facts":null"#));
    round_trip(&hello);
    let facts =
        machsim_core::catalog::Mapped::of(catalog.get("sienci-longmill-mk2-30x30").unwrap())
            .unwrap()
            .machine_facts();
    if let ServerMessage::Hello { machine_facts, .. } = &mut hello {
        *machine_facts = Some(facts);
    }
    round_trip(&hello);
}

#[test]
fn c20_a_format_6_hello_fails_naming_both_versions() {
    let hello = Playback::live(Machine::generic_3axis()).hello();
    let line = encode_server(&hello).replace(r#""format_version":17"#, r#""format_version":7"#);
    let error = decode_server(1, &line).unwrap_err().to_string();
    assert!(
        error.contains("format 7") && error.contains("speaks 17"),
        "{error}"
    );
}
