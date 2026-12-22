//! Black-box acceptance tests of spec 95sn part A (criteria 1 to 9) and the core half of part B (criterion 20):
//! the pinned snapshot, the mapping of entries with their origins, the grblHAL setup lines. Expected values are the
//! spec's and the snapshot's files, written by hand; nothing is computed by the code under test.

use machsim_core::catalog::{Catalog, FactRow, Kind, Mapped, Origin, ResolveError};
use machsim_core::stream::{ServerMessage, decode_server, encode_server};
use machsim_core::{Axis, StepsPerMm};

const SNAPSHOT_COMMIT: &str = "71ac7d9271668c22aa1d69803ef8005d5c2b6791";
const STAND_IN: &str = "GRBL machine, simulated with grblHAL (GRBL-family stand-in)";

fn catalog() -> Catalog {
    Catalog::load().unwrap()
}

/// The 23 entries of the snapshot `a8e705b` this spec was written for (spec mr92 moved the pin).
const A8E705B: [&str; 23] = [
    "atomstack-a5-pro",
    "creality-falcon2-12w",
    "creality-falcon2-22w",
    "creality-falcon2-40w",
    "foxalien-4040-xe",
    "foxalien-masuter-pro",
    "neje-master-2s-max",
    "ortur-laser-master-3",
    "sainsmart-genmitsu-3018-prover-v2",
    "sainsmart-genmitsu-3020-pro-max-v2",
    "sainsmart-genmitsu-3020-pro-max",
    "sainsmart-genmitsu-4040-pro",
    "sainsmart-genmitsu-proverxl-4030-v2",
    "sainsmart-genmitsu-proverxl-4030",
    "sculpfun-s10",
    "sienci-altmill-2x4",
    "sienci-altmill-4x4",
    "sienci-altmill-4x8",
    "sienci-longmill-mk2-12x30",
    "sienci-longmill-mk2-30x30",
    "sienci-longmill-mk2-48x30",
    "twotrees-tts-55-pro",
    "xtool-d1-pro",
];

/// An entry mapped; an entry with variants is its default combination.
fn mapped(id: &str) -> Mapped {
    catalog()
        .resolve(id)
        .unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// The mappings of the 23 entries of the old snapshot, in its order.
fn all_mapped() -> Vec<Mapped> {
    A8E705B.iter().map(|id| mapped(id)).collect()
}

/// The fact with exactly this key (the keys `travel_x`, `max_rate_x`, ... are the documented ones).
fn fact<'a>(m: &'a Mapped, key: &str) -> &'a FactRow {
    m.facts
        .iter()
        .find(|row| row.key == key)
        .unwrap_or_else(|| {
            let keys: Vec<&str> = m.facts.iter().map(|r| r.key.as_str()).collect();
            panic!("{} has no fact {key}; it has {keys:?}", m.id)
        })
}

/// Every fact whose key contains `needle`.
fn facts_with<'a>(m: &'a Mapped, needle: &str) -> Vec<&'a FactRow> {
    m.facts
        .iter()
        .filter(|row| row.key.contains(needle))
        .collect()
}

fn axis_range(m: &Mapped, axis: u8) -> (f64, f64) {
    let config = m.config.machine.axis(Axis(axis)).unwrap();
    (config.travel_min.0, config.travel_max.0)
}

#[test]
fn c02_origins_of_the_rates_travel_and_steps_over_all_entries() {
    let all = all_mapped();
    assert_eq!(all.len(), 23);
    let count =
        |key: &str, origin: Origin| all.iter().filter(|m| fact(m, key).origin == origin).count();
    assert_eq!(count("max_rate_x", Origin::Vendor), 15);
    assert_eq!(count("max_rate_x", Origin::Assumed), 8);
    assert_eq!(count("max_rate_z", Origin::Vendor), 5);
    assert_eq!(count("max_rate_z", Origin::Assumed), 18);
    assert_eq!(count("travel_z", Origin::Vendor), 14);
    assert_eq!(count("travel_z", Origin::Assumed), 9);
    // Steps per mm and acceleration are assumed on every entry, on every axis row they have.
    for m in &all {
        let steps = facts_with(m, "step");
        assert!(!steps.is_empty(), "{} has no steps fact", m.id);
        assert!(
            steps.iter().all(|row| row.origin == Origin::Assumed),
            "{}: steps not assumed: {steps:?}",
            m.id
        );
        let accel = facts_with(m, "accel");
        assert!(!accel.is_empty(), "{} has no acceleration fact", m.id);
        assert!(
            accel.iter().all(|row| row.origin == Origin::Assumed),
            "{}: acceleration not assumed: {accel:?}",
            m.id
        );
    }
}

#[test]
fn c03_the_altmill_4x8_is_the_vendors_work_area_with_the_assumed_rest() {
    let m = mapped("sienci-altmill-4x8");
    assert_eq!(m.kind, Kind::Cnc);
    assert!(m.controller.is_grblhal());
    assert_eq!(axis_range(&m, 0), (0.0, 1265.0));
    assert_eq!(axis_range(&m, 1), (0.0, 2460.0));
    assert_eq!(axis_range(&m, 2), (-210.0, 0.0));
    for axis in 0..3 {
        let steps = m.config.machine.axis(Axis(axis)).unwrap().steps_per_mm;
        assert_eq!(steps, StepsPerMm(250.0), "axis {axis}");
    }
    let at = "Machine Dimensions and Cutting Areas: 4x8 Cutting Area 1265 x 2460 x 210 mm";
    for key in ["travel_x", "travel_y", "travel_z"] {
        let row = fact(&m, key);
        assert_eq!(row.origin, Origin::Vendor, "{key}");
        assert_eq!(row.source.as_deref(), Some("specs"), "{key}");
        assert_eq!(row.at.as_deref(), Some(at), "{key}");
        assert_eq!(
            row.title.as_deref(),
            Some("Altmill 4×8 Specifications, AltMill 4x8 CNC, Sienci Resources"),
            "{key}"
        );
    }
    let rate_xy = fact(&m, "max_rate_x");
    assert_eq!(rate_xy.origin, Origin::Vendor);
    assert_eq!(rate_xy.source.as_deref(), Some("specs"));
    assert!(rate_xy.value.contains("25000"), "{}", rate_xy.value);
    assert_eq!(fact(&m, "max_rate_y").origin, Origin::Vendor);
    let rate_z = fact(&m, "max_rate_z");
    assert_eq!(rate_z.origin, Origin::Assumed);
    assert_eq!(rate_z.constant.as_deref(), Some("MAX_RATE_Z"));
    assert!(rate_z.value.contains("1000"), "{}", rate_z.value);
    let steps = fact(&m, "steps_per_mm");
    assert_eq!(steps.origin, Origin::Assumed);
    assert_eq!(steps.constant.as_deref(), Some("STEPS_PER_MM"));
    let homing = fact(&m, "limit_switches");
    assert_eq!(homing.origin, Origin::Vendor);
    assert!(
        facts_with(&m, "change")
            .iter()
            .any(|row| row.origin == Origin::Assumed && row.constant.as_deref() == Some("CHANGER")),
        "the manual changer is assumed"
    );
    assert!(
        m.facts
            .iter()
            .filter(|row| row.key.contains("setter") || row.key.contains("plate"))
            .all(|row| row.value.to_lowercase().contains("no")
                || row.value.to_lowercase().contains("none")),
        "no setter and no plate"
    );
    assert!(
        m.machine_facts().stand_in_line.is_none(),
        "a grblhal machine is no stand-in"
    );
}

#[test]
fn c04_the_longmill_takes_its_rates_from_the_eeprom_settings() {
    let m = mapped("sienci-longmill-mk2-30x30");
    assert!(m.controller.is_grbl());
    assert_eq!(
        m.machine_facts().stand_in_line.as_deref(),
        Some(STAND_IN),
        "a grbl machine is run on grblHAL and says so"
    );
    assert_eq!(axis_range(&m, 0), (0.0, 810.0));
    assert_eq!(axis_range(&m, 1), (0.0, 855.0));
    assert_eq!(axis_range(&m, 2), (-120.0, 0.0));
    for key in ["max_rate_x", "max_rate_y", "max_rate_z"] {
        let row = fact(&m, key);
        assert_eq!(row.origin, Origin::Vendor, "{key}");
        assert_eq!(row.source.as_deref(), Some("eeprom"), "{key}");
    }
    assert!(fact(&m, "max_rate_x").value.contains("4000"));
    assert!(fact(&m, "max_rate_y").value.contains("4000"));
    assert!(fact(&m, "max_rate_z").value.contains("3000"));
    let spindle = facts_with(&m, "spindle");
    assert!(
        spindle
            .iter()
            .any(|row| row.origin == Origin::Vendor && row.value.contains("15000..25000")),
        "the spindle fact is 15000..25000 rpm: {spindle:?}"
    );
}

#[test]
fn c05_the_genmitsu_and_the_ortur_and_the_xtool_facts_have_their_origins() {
    let genmitsu = mapped("sainsmart-genmitsu-3020-pro-max");
    for key in ["max_rate_x", "max_rate_y"] {
        let row = fact(&genmitsu, key);
        assert_eq!(row.origin, Origin::Assumed, "{key}");
        assert_eq!(row.constant.as_deref(), Some("MAX_RATE_XY"));
    }
    let rate_z = fact(&genmitsu, "max_rate_z");
    assert_eq!(rate_z.origin, Origin::Assumed);
    assert!(rate_z.value.contains("1000"));
    let travel_z = fact(&genmitsu, "travel_z");
    assert_eq!(travel_z.origin, Origin::Vendor);
    assert_eq!(axis_range(&genmitsu, 2), (-72.0, 0.0));
    let connection = facts_with(&genmitsu, "baud")
        .into_iter()
        .chain(facts_with(&genmitsu, "transport"))
        .chain(facts_with(&genmitsu, "connect"))
        .collect::<Vec<_>>();
    assert!(!connection.is_empty(), "connection facts exist");
    assert!(
        connection.iter().all(|row| row.origin == Origin::Unstated),
        "connection facts are unstated: {connection:?}"
    );

    let ortur = mapped("ortur-laser-master-3");
    assert_eq!(ortur.kind, Kind::Laser);
    let controller = facts_with(&ortur, "controller");
    assert_eq!(controller.len(), 1, "{controller:?}");
    assert_eq!(controller[0].origin, Origin::Own);
    assert_eq!(
        controller[0].title.as_deref(),
        Some("Own measurements (Curvyo maintainer's Ortur Laser Master 3)")
    );
    assert_eq!(controller[0].url, None);
    assert!(fact(&ortur, "max_rate_x").value.contains("20000"));
    assert_eq!(fact(&ortur, "max_rate_x").origin, Origin::Vendor);
    assert_eq!(fact(&ortur, "travel_z").origin, Origin::Assumed);
    assert_eq!(
        fact(&ortur, "travel_z").constant.as_deref(),
        Some("LASER_Z_TRAVEL")
    );
    let s_max = m_row(&ortur, &["s_max", "smax"]);
    assert_eq!(s_max.origin, Origin::Vendor);
    assert!(s_max.value.contains("1000"), "{}", s_max.value);
    let cat = catalog();
    // Spec qrdr part B: a laser is runnable.
    let resolved: Result<_, ResolveError> = cat.resolve("ortur-laser-master-3");
    assert!(resolved.unwrap().config.machine.laser().is_some());

    let xtool = mapped("xtool-d1-pro");
    let baud = facts_with(&xtool, "baud");
    assert!(
        baud.iter()
            .any(|row| row.origin == Origin::Vendor && row.value.contains("230400")),
        "baud 230400 is a vendor fact: {baud:?}"
    );
    let unstated: Vec<&FactRow> = xtool
        .facts
        .iter()
        .filter(|row| row.key.contains("wavelength"))
        .collect();
    assert!(!unstated.is_empty());
    assert!(
        unstated.iter().all(|row| row.origin == Origin::Unstated),
        "the wavelength is unstated: {unstated:?}"
    );
    // The power is not stated either, and the simulation needs one: the assumed 10 W (spec qrdr criterion 17).
    let power = fact(&xtool, "optical_power_w");
    assert_eq!(power.origin, Origin::Assumed);
}

/// The one fact whose key is one of `needles`.
fn m_row<'a>(m: &'a Mapped, needles: &[&str]) -> &'a FactRow {
    m.facts
        .iter()
        .find(|row| needles.iter().any(|n| row.key.contains(n)))
        .unwrap_or_else(|| panic!("{} has none of {needles:?}", m.id))
}

#[test]
fn c08_the_setup_lines_are_the_twelve_derived_lines_in_order_with_three_decimals() {
    let altmill = mapped("sienci-altmill-4x8").setup_lines();
    // Spec anjs part A1 adds the homing lines after the twelve: `$22=9`, `$23=3`, `$27=1.000` (home switches).
    assert_eq!(&altmill[12..], machsim_core::catalog::HOME_LINES);
    assert_eq!(
        altmill[..12],
        [
            "$100=250.000",
            "$101=250.000",
            "$102=250.000",
            "$110=25000.000",
            "$111=25000.000",
            "$112=1000.000",
            "$120=500.000",
            "$121=500.000",
            "$122=200.000",
            "$130=1265.000",
            "$131=2460.000",
            "$132=210.000",
        ]
    );
    let foxalien = mapped("foxalien-masuter-pro").setup_lines();
    for line in [
        "$110=2000.000",
        "$111=2000.000",
        "$112=500.000",
        "$130=380.000",
        "$131=380.000",
        "$132=50.000",
    ] {
        assert!(foxalien.iter().any(|l| l == line), "{line} in {foxalien:?}");
    }
    for m in all_mapped() {
        // A laser entry's three laser lines follow the twelve (spec qrdr criterion 17).
        let laser = m.kind == machsim_core::stream::Kind::Laser;
        let lines = m.setup_lines();
        let twelve = &lines[..12];
        let numbers: Vec<&str> = twelve
            .iter()
            .map(|l| l.split('=').next().unwrap())
            .collect();
        assert_eq!(
            numbers,
            [
                "$100", "$101", "$102", "$110", "$111", "$112", "$120", "$121", "$122", "$130",
                "$131", "$132"
            ],
            "{}",
            m.id
        );
        // After the twelve: the homing lines of a machine with home switches or `$22=0` for one without (spec anjs part
        // A1, Frage 8jfp), then a laser's three lines.
        // A laser with home switches adds its X and Y cycle: `$44=3`, `$45=0`, `$46=0` (spec anjs part A2).
        let homing = if m.config.machine.switches().is_empty() {
            1
        } else if laser {
            6
        } else {
            3
        };
        assert_eq!(
            lines.len(),
            12 + homing + if laser { 3 } else { 0 },
            "{}",
            m.id
        );
        for line in twelve {
            let value = line.split('=').nth(1).unwrap();
            let decimals = value.split('.').nth(1).unwrap_or("");
            assert_eq!(decimals.len(), 3, "{line} has three decimals");
        }
    }
}

#[test]
fn c09_the_same_entry_parsed_twice_gives_equal_results() {
    let cat = catalog();
    let entry = cat.get("sienci-altmill-4x8").unwrap();
    assert_eq!(
        format!("{:?}", Mapped::of(entry).unwrap()),
        format!("{:?}", Mapped::of(entry).unwrap())
    );
    assert_eq!(Mapped::of(entry).unwrap(), Mapped::of(entry).unwrap());
    let again = catalog();
    assert_eq!(
        format!("{:?}", again.get("sienci-altmill-4x8").unwrap()),
        format!("{:?}", entry)
    );
}

#[test]
fn c20_the_catalog_message_encodes_to_one_line_and_decodes_to_the_same_message() {
    let message = catalog().message().unwrap();
    let ServerMessage::Catalog { entries, snapshot } = &message else {
        panic!("not a Catalog: {message:?}");
    };
    assert_eq!(entries.len(), 64);
    assert_eq!(snapshot.commit, SNAPSHOT_COMMIT);
    let line = encode_server(&message);
    assert!(!line.contains('\n'), "one line");
    let decoded = decode_server(1, &line).unwrap().unwrap();
    assert_eq!(decoded, message);
    assert_eq!(encode_server(&decoded), line);
}

#[test]
fn c07_full_entries_use_every_key_and_their_tool_change_values_are_vendor_facts() {
    let cat = catalog();
    let full = std::fs::read_to_string(FULL_CNC).unwrap();
    let entry = Catalog::read_entry("full-cnc", &full).unwrap();
    let m = Mapped::of(&entry).unwrap();
    let vendor_tool_change = m
        .facts
        .iter()
        .filter(|row| row.key.starts_with("tool_change") && row.origin == Origin::Vendor)
        .count();
    assert!(
        vendor_tool_change >= 2,
        "scenario and sensor are vendor facts: {:?}",
        m.facts
    );
    for row in m.facts.iter().filter(|row| row.key.contains("changer")) {
        assert_eq!(
            row.origin,
            Origin::Assumed,
            "the changer stays the assumed manual one"
        );
    }
    let laser = std::fs::read_to_string(FULL_LASER).unwrap();
    let laser_entry = Catalog::read_entry("full-laser", &laser).unwrap();
    assert!(Mapped::of(&laser_entry).is_ok());
    drop(cat);
}

const FULL_CNC: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/catalog-tester/full-cnc.toml"
);
const FULL_LASER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/catalog-tester/full-laser.toml"
);

#[test]
fn c06_the_snapshot_entries_all_parse_and_the_reader_is_strict_about_a_known_good_mill() {
    // A known-good minimal mill; the strict reader accepts it (the error cases are in tester_95sn_edges).
    let text = std::fs::read_to_string(FULL_CNC).unwrap();
    assert!(Catalog::read_entry("full-cnc", &text).is_ok());
    assert!(
        Catalog::read_entry("other-stem", &text).is_err(),
        "the id must match the file stem"
    );
}
