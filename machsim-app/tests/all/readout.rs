//! Criteria 23 and 25 (texts): readout, time line, status chip.

use machsim_app::model::Connection;
use machsim_app::net::NetEvent;
use machsim_app::readout;
use machsim_core::stream::{ServerMessage, Source, SpeedFactor};
use machsim_core::{Ns, SpindleS, ToolNumber};

use crate::support::{Harness, hello, position, recorded_hello, state};

#[test]
fn c23_the_readout_shows_axes_spindle_coolant_tool_and_time() {
    let mut h = Harness::new();
    h.feed(recorded_hello());
    h.feed(position(83_400_000_000 / 1000, 10.0, 20.5, -5.12345));
    h.feed(ServerMessage::Spindle {
        at_ns: Ns(1),
        on: true,
        ccw: false,
        s: SpindleS::whole(12_000),
    });
    h.feed(ServerMessage::Coolant {
        at_ns: Ns(1),
        flood: true,
        mist: true,
    });
    h.feed(ServerMessage::Tool {
        programmed: None,
        at_ns: Ns(1),
        tool: ToolNumber(2),
    });
    h.feed(state(true, SpeedFactor::Factor(2.0), 83_400_000_000));
    let sim = h.sim();
    assert_eq!(readout::axes(sim), ["10.000", "20.500", "-5.123"]);
    assert_eq!(readout::spindle(sim), "12000 rpm cw");
    assert_eq!(readout::coolant(sim), "flood + mist");
    assert_eq!(readout::tool(sim), "T2");
    assert_eq!(readout::time_line(sim), "01:23.4 / 01:00.0");
    assert_eq!(readout::speed(sim.speed), "2x");
    h.feed(ServerMessage::Spindle {
        at_ns: Ns(2),
        on: true,
        ccw: true,
        s: SpindleS::whole(800),
    });
    assert_eq!(readout::spindle(h.sim()), "800 rpm ccw");
    h.feed(ServerMessage::Spindle {
        at_ns: Ns(3),
        on: false,
        ccw: false,
        s: SpindleS::whole(0),
    });
    assert_eq!(readout::spindle(h.sim()), "off");
}

#[test]
fn c23_the_timeline_handle_follows_the_time() {
    let mut h = Harness::new();
    h.feed(recorded_hello()); // 60 s
    h.feed(state(false, SpeedFactor::Factor(1.0), 15_000_000_000));
    assert!((readout::timeline_fraction(h.sim()) - 0.25).abs() < 1e-9);
    h.feed(state(false, SpeedFactor::Factor(1.0), 60_000_000_000));
    assert!((readout::timeline_fraction(h.sim()) - 1.0).abs() < 1e-9);
}

#[test]
fn c23_a_live_run_shows_elapsed_time_only() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(hello(Source::Live, None, &[]));
    h.feed(position(5_000_000_000, 1.0, 1.0, 1.0));
    assert_eq!(readout::time_line(h.sim()), "00:05.0");
    assert_eq!(readout::timeline_fraction(h.sim()), 0.0);
    // Part D: the chip names the source and the job or machine as ux-notes.md shows it ("Recorded \u{b7} pine-sign").
    assert_eq!(readout::status(h.sim()), "Live \u{b7} generic-3axis");
}

#[test]
fn c25_the_status_texts() {
    let mut h = Harness::new();
    assert_eq!(
        readout::status(h.sim()),
        "No server at /run/test/machsim.sock"
    );
    h.event(NetEvent::Connected);
    h.feed(recorded_hello());
    assert_eq!(readout::status(h.sim()), "Recorded \u{b7} generic-3axis");
    h.event(NetEvent::Closed);
    assert_eq!(readout::status(h.sim()), "Disconnected");
    assert_eq!(h.sim().connection, Connection::Disconnected);
    h.event(NetEvent::Unsupported {
        found: 2,
        supported: 1,
    });
    assert_eq!(
        readout::status(h.sim()),
        "stream format 2 not supported, this app speaks 1"
    );
}

#[test]
fn c25_the_clock_formats_minutes_seconds_and_tenths() {
    assert_eq!(readout::clock(Ns(0)), "00:00.0");
    assert_eq!(readout::clock(Ns(59_940_000_000)), "00:59.9");
    assert_eq!(readout::clock(Ns(3_599_990_000_000)), "59:59.9");
    assert_eq!(readout::clock(Ns(61_000_000_000)), "01:01.0");
}
