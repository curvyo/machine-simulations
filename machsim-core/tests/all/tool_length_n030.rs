//! Spec n030 criteria 10, 11 and 13 on the recorded runs of `tests/fixtures/tool-length*.events.txt.gz`: what the
//! real simulator did with `tool-length.nc` (transcripts next to them), and what the core makes of it. Expected values
//! are the spec's, written by hand.

use machsim_core::config::{parse_machine, parse_material, parse_tools, probes_of};
use machsim_core::cut::StockRun;
use machsim_core::probe::{ContactModel, transitions};
use machsim_core::stock::Stock;
use machsim_core::{ClockRate, FirmwareEvent, Mm, ToolNumber, parse_events};

use crate::support::fixture;

struct Job {
    machine: machsim_core::config::MachineConfig,
    model: ContactModel,
    run: StockRun,
    events: Vec<FirmwareEvent>,
}

/// The probe router job of `events_file`, with T2's gauge length replaced by `gauge_of_t2`.
fn job(events_file: &str, gauge_of_t2: &str) -> Job {
    let read = |path: &str| {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join(path),
        )
        .unwrap()
    };
    let machine =
        parse_machine("probe-router", &read("config/machines/probe-router.toml")).unwrap();
    let tools = parse_tools(
        "probe-tools",
        &read("config/tools/probe-tools.toml").replace(
            "gauge_length = 32.5",
            &format!("gauge_length = {gauge_of_t2}"),
        ),
    )
    .unwrap()
    .tools;
    let material = parse_material("pine-probe", &read("config/materials/pine-probe.toml")).unwrap();
    let (probes, _) = probes_of("probe-router", &machine, Some(material.bounds.top_z));
    let model = ContactModel::new(&machine.machine, probes, &tools).unwrap();
    let stock = Stock::new(material.bounds, material.cell).unwrap();
    let mut run = StockRun::new(&machine.machine, stock, tools);
    let events = parse_events(&fixture(events_file), ClockRate::GRBLHAL_SIM).unwrap();
    run.feed(&events).unwrap();
    Job {
        machine,
        model,
        run,
        events,
    }
}

fn distance_to_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

/// Depth (mm) of every cell whose centre is within 1 mm of the line `y` and between x 32 and 68.
fn line_depths(stock: &Stock, y: f64) -> Vec<f64> {
    let mut out = Vec::new();
    for j in 0..stock.ny() {
        for i in 0..stock.nx() {
            let (cx, cy) = stock.cell_centre(i, j);
            if (cy.0 - y).abs() <= 1.0 && (32.0..=68.0).contains(&cx.0) {
                out.push(f64::from(stock.top().0 - stock.height(i, j).unwrap().0) / 1000.0);
            }
        }
    }
    assert!(out.len() > 100, "{} cells on the line", out.len());
    out
}

fn assert_depth(stock: &Stock, y: f64, expected: f64) {
    for depth in line_depths(stock, y) {
        assert!(
            (depth - expected).abs() <= 0.01,
            "line {y}: depth {depth}, expected {expected}"
        );
    }
}

fn assert_nothing_else_cut(stock: &Stock) {
    let (line1, line2) = (((30.0, 40.0), (70.0, 40.0)), ((30.0, 50.0), (70.0, 50.0)));
    for j in 0..stock.ny() {
        for i in 0..stock.nx() {
            let (cx, cy) = stock.cell_centre(i, j);
            let p = (cx.0, cy.0);
            let near = distance_to_segment(p, line1.0, line1.1)
                .min(distance_to_segment(p, line2.0, line2.1));
            if near > 3.1 {
                assert_eq!(
                    stock.height(i, j).unwrap(),
                    stock.top(),
                    "cell {i},{j} at {p:?} was cut"
                );
            }
        }
    }
}

#[test]
fn c10_the_measuring_program_cuts_2_and_1_mm_and_nothing_else() {
    let job = job("tool-length.events.txt.gz", "32.5");
    let stock = job.run.stock();
    assert_depth(stock, 40.0, 2.0);
    assert_depth(stock, 50.0, 1.0);
    assert_nothing_else_cut(stock);
}

#[test]
fn c11_a_wrong_length_shows_in_the_fixed_program_but_not_in_the_measured_one() {
    // The library says T2 is 3 mm longer than the controller's value assumes.
    let measured = job("tool-length-t2-35.5.events.txt.gz", "35.5");
    assert_depth(measured.run.stock(), 40.0, 2.0);
    assert_depth(measured.run.stock(), 50.0, 1.0);
    let fixed = job("tool-length-fixed.events.txt.gz", "35.5");
    assert_depth(fixed.run.stock(), 40.0, 2.0);
    assert_depth(fixed.run.stock(), 50.0, 4.0);

    // With the unchanged library the fixed program cuts the same stock as the measuring one, cell for cell.
    let same = job("tool-length-fixed.events.txt.gz", "32.5");
    let original = job("tool-length.events.txt.gz", "32.5");
    assert_eq!(same.run.stock().heights(), original.run.stock().heights());
}

#[test]
fn c13_the_p_events_of_the_recording_are_the_transitions_the_core_computes() {
    for (file, gauge) in [
        ("tool-length.events.txt.gz", "32.5"),
        ("tool-length-t2-35.5.events.txt.gz", "35.5"),
        ("tool-length-fixed.events.txt.gz", "32.5"),
    ] {
        let job = job(file, gauge);
        let computed = transitions(&job.model.rules(), &job.machine.machine, &job.events);
        // The recording's P events, each with the number of non-P events before it: the step it follows.
        let mut recorded = Vec::new();
        let mut others = 0_usize;
        for event in &job.events {
            match event {
                FirmwareEvent::Probe { triggered, at } => {
                    recorded.push((others - 1, *at, *triggered))
                }
                _ => others += 1,
            }
        }
        // `transitions` indexes the full list; map each to the same "events before it that are not P" count.
        let computed: Vec<(usize, machsim_core::Ns, bool)> = computed
            .iter()
            .map(|t| {
                let before = job.events[..t.index]
                    .iter()
                    .filter(|event| !matches!(event, FirmwareEvent::Probe { .. }))
                    .count();
                (before, t.at, t.triggered)
            })
            .collect();
        assert!(!recorded.is_empty(), "{file}");
        assert_eq!(computed, recorded, "{file}");
    }
}

#[test]
fn c10_the_recorded_contacts_are_at_the_spec_heights() {
    // Fixed values of the transcript: the plate at -10, the setter at -30 (T1) and -37.5 (T2).
    let job = job("tool-length.events.txt.gz", "32.5");
    let state = {
        let run = machsim_core::Run::new(job.machine.machine.clone(), job.events.clone()).unwrap();
        run
    };
    // Position of the Z axis at each P 1 event: the contact heights.
    let mut z_at_contact = Vec::new();
    let mut machine_state = machsim_core::MachineState::new(&job.machine.machine);
    for event in state.events() {
        machine_state.apply(event).unwrap();
        if let FirmwareEvent::Probe {
            triggered: true, ..
        } = event
        {
            z_at_contact.push(machine_state.position()[2]);
        }
    }
    assert_eq!(z_at_contact, [Mm(-10.0), Mm(-30.0), Mm(-37.5)]);
    assert_eq!(machine_state.tool(), Some(ToolNumber(2)));
}
