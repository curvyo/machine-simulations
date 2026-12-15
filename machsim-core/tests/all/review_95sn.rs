//! Review findings of spec 95sn: the reader reports the first problem of the file even when `[machine]` is wrong, and
//! the facts rows show the value the firmware is configured with.

use machsim_core::catalog::{Catalog, Mapped, Origin};
use machsim_core::{Axis, StepsPerMm};

const HEAD: &str = "schema = 1\nid = \"probe\"\nname = \"Probe\"\nvendor = \"V\"\n\n[[sources]]\nid = \"manual\"\ntitle = \"M\"\nurl = \"https://example.com/m\"\n\n";

fn machine(kind: &str) -> String {
    format!(
        "[machine]\nkind = {{ v = \"{kind}\", src = \"manual\", at = \"p. 1\" }}\ncontroller = {{ v = \"grbl\", src = \"manual\", at = \"p. 1\" }}\nwork_area = {{ v = [300, 200], src = \"manual\", at = \"p. 1\" }}\n"
    )
}

#[test]
fn an_earlier_connection_problem_is_reported_before_a_later_machine_problem() {
    let text = format!(
        "{HEAD}[connection]\nbaud = {{ v = 0, src = \"manual\", at = \"p. 2\" }}\n\n{}",
        machine("lathe")
    );
    let error = Catalog::read_entry("probe", &text).expect_err("two problems");
    assert_eq!(error.line, 12, "{error}");
    assert!(error.message.contains("baud"), "{error}");
}

#[test]
fn an_earlier_settings_problem_is_reported_before_a_later_machine_problem() {
    let text = format!(
        "{HEAD}[settings]\n\"$abc\" = {{ v = 1, src = \"manual\", at = \"p. 2\" }}\n\n{}",
        machine("lathe")
    );
    let error = Catalog::read_entry("probe", &text).expect_err("two problems");
    assert_eq!(error.line, 12, "{error}");
    assert!(error.message.contains("$abc"), "{error}");
}

#[test]
fn a_machine_problem_alone_is_still_reported_at_its_line() {
    let text = format!("{HEAD}{}", machine("lathe"));
    let error = Catalog::read_entry("probe", &text).expect_err("lathe");
    assert_eq!(error.line, 12, "{error}");
    assert!(error.message.contains("machine.kind"), "{error}");
}

#[test]
fn a_vendor_value_for_steps_or_acceleration_is_what_the_row_shows_and_what_the_machine_uses() {
    let text = format!(
        "{HEAD}{}\n[settings]\n\"$100\" = {{ v = 800, src = \"manual\", at = \"p. 2\" }}\n\"$101\" = {{ v = 800, src = \"manual\", at = \"p. 2\" }}\n\"$102\" = {{ v = 800, src = \"manual\", at = \"p. 2\" }}\n\"$120\" = {{ v = 800, src = \"manual\", at = \"p. 2\" }}\n\"$121\" = {{ v = 800, src = \"manual\", at = \"p. 2\" }}\n\"$122\" = {{ v = 300, src = \"manual\", at = \"p. 2\" }}\n",
        machine("cnc")
    );
    let entry = Catalog::read_entry("probe", &text).expect("valid");
    let mapped = Mapped::of(&entry).expect("maps");
    let row = |key: &str| mapped.facts.iter().find(|r| r.key == key).expect(key);
    assert_eq!(
        mapped.config.machine.axis(Axis(0)).unwrap().steps_per_mm,
        StepsPerMm(800.0)
    );
    for (key, value) in [
        ("steps_per_mm", "800 steps/mm"),
        ("acceleration_xy", "800 mm/s²"),
        ("acceleration_z", "300 mm/s²"),
    ] {
        assert_eq!(row(key).value, value, "{key}");
        assert_eq!(row(key).origin, Origin::Vendor, "{key}");
    }
}

#[test]
fn axes_that_differ_are_listed_by_axis_and_the_unstated_ones_stay_assumed() {
    let text = format!(
        "{HEAD}{}\n[settings]\n\"$100\" = {{ v = 800, src = \"manual\", at = \"p. 2\" }}\n",
        machine("cnc")
    );
    let mapped = Mapped::of(&Catalog::read_entry("probe", &text).expect("valid")).expect("maps");
    let row = mapped
        .facts
        .iter()
        .find(|r| r.key == "steps_per_mm")
        .unwrap();
    assert_eq!(row.value, "x 800, y 250, z 250 steps/mm");
    assert_eq!(row.origin, Origin::Vendor);
    let accel = mapped
        .facts
        .iter()
        .find(|r| r.key == "acceleration_xy")
        .unwrap();
    assert_eq!(accel.origin, Origin::Assumed);
}
