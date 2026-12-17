//! Spec qrdr part C (criteria 25, 27) and part D (criterion 33): the dose map in the stream, played and seeked.

use machsim_core::dose::{DoseMap, LaserRun, Meter};
use machsim_core::playback::Playback;
use machsim_core::stock::CellRect;
use machsim_core::stream::{ClientMessage, ServerMessage, SpeedFactor, WarningCode};
use machsim_core::{Ns, Run};

use crate::dose_qrdr::{events, machine, sheet};

const TICK: Ns = Ns(16_666_667);

fn playback(name: &str) -> Playback {
    let run = Run::new(machine("diode-laser-10w"), events(name)).unwrap();
    Playback::recorded(&run)
        .unwrap()
        .with_sheet(Some(sheet("plywood-3mm")))
}

/// What a client holds after the messages: the dose map (zeroed by `Reset`), the last meter and the warnings.
struct Client {
    map: DoseMap,
    meter: Option<Meter>,
    warnings: Vec<WarningCode>,
}

impl Client {
    fn new() -> Client {
        Client {
            map: DoseMap::new(&sheet("plywood-3mm")),
            meter: None,
            warnings: Vec::new(),
        }
    }

    fn fold(&mut self, messages: &[ServerMessage]) {
        for message in messages {
            match message {
                ServerMessage::Reset { .. } => self.map = DoseMap::new(&sheet("plywood-3mm")),
                ServerMessage::DoseDelta {
                    i0,
                    j0,
                    w,
                    h,
                    ujmm2,
                    ..
                } => {
                    assert!(self.map.set_cells(
                        CellRect {
                            i0: *i0,
                            j0: *j0,
                            w: *w,
                            h: *h
                        },
                        ujmm2
                    ));
                }
                ServerMessage::Meter { meter, .. } => self.meter = Some(meter.clone()),
                ServerMessage::Warning { code, .. } => self.warnings.push(*code),
                _ => {}
            }
        }
    }
}

/// Plays at speed `max` until the clock has passed `until`.
fn play_to(playback: &mut Playback, client: &mut Client, until: Ns) {
    client.fold(&playback.handle(&ClientMessage::Speed {
        factor: SpeedFactor::Max,
    }));
    client.fold(&playback.handle(&ClientMessage::Play));
    while playback.now() < until {
        let out = playback.advance(TICK);
        client.fold(&out);
        if out.iter().any(|m| matches!(m, ServerMessage::Ended { .. })) {
            break;
        }
    }
}

#[test]
fn c25_a_seek_gives_the_dose_map_of_playing_to_that_time_byte_for_byte() {
    let duration = playback("laser-line-2pass.events.txt.gz").duration();
    for share in [0.2, 0.55, 0.9] {
        let target = Ns((duration.0 as f64 * share) as u64);
        let mut played = playback("laser-line-2pass.events.txt.gz");
        let mut playing = Client::new();
        client_begin(&mut played, &mut playing);
        play_to(&mut played, &mut playing, target);
        let reached = played.now();
        let mut seeked = playback("laser-line-2pass.events.txt.gz");
        let mut seeking = Client::new();
        client_begin(&mut seeked, &mut seeking);
        seeking.fold(&seeked.handle(&ClientMessage::Seek {
            at_ns: i64::try_from(reached.0).unwrap(),
        }));
        assert_eq!(playing.map.values(), seeking.map.values(), "at {reached:?}");
        // The meter is sent every 250 ms of simulated time while playing, so only a seek is exact at any `t`.
        let direct = played.laser().unwrap().meter();
        assert_eq!(
            seeking.meter.as_ref().map(|m| m.by_s.len()),
            Some(direct.by_s.len())
        );
        assert!(
            playing.map.values().iter().any(|v| *v > 0),
            "something burned by {reached:?}"
        );
        // The server's own map is the same as the client's.
        assert_eq!(
            played.laser().unwrap().map().unwrap().values(),
            playing.map.values()
        );
    }
}

fn client_begin(playback: &mut Playback, client: &mut Client) {
    client.fold(&playback.begin());
}

#[test]
fn c25_two_replays_give_identical_maps_and_meters() {
    let mut a = (playback("laser-line.events.txt.gz"), Client::new());
    let mut b = (playback("laser-line.events.txt.gz"), Client::new());
    for (p, c) in [&mut a, &mut b] {
        client_begin(p, c);
        play_to(p, c, Ns(u64::MAX));
    }
    assert_eq!(a.1.map.values(), b.1.map.values());
    assert_eq!(a.1.meter, b.1.meter);
    // The end meter is the one of the events fed straight into a run.
    let mut direct =
        LaserRun::new(&machine("diode-laser-10w"), Some(sheet("plywood-3mm"))).unwrap();
    for event in &events("laser-line.events.txt.gz") {
        direct.apply(event);
    }
    assert_eq!(a.1.meter, Some(direct.meter()));
    assert_eq!(a.1.map.values(), direct.map().unwrap().values());
}

#[test]
fn c33_a_warning_is_sent_once_and_not_again_after_a_seek() {
    let mut p = playback("laser-line-2pass.events.txt.gz");
    let mut c = Client::new();
    client_begin(&mut p, &mut c);
    play_to(&mut p, &mut c, Ns(u64::MAX));
    let air = |c: &Client| {
        c.warnings
            .iter()
            .filter(|w| **w == WarningCode::CutWithoutAir)
            .count()
    };
    assert_eq!(air(&c), 1, "{:?}", c.warnings);
    c.fold(&p.handle(&ClientMessage::Seek { at_ns: 0 }));
    c.fold(&p.handle(&ClientMessage::Seek { at_ns: i64::MAX }));
    assert_eq!(air(&c), 1, "{:?}", c.warnings);
}

#[test]
fn c27_the_meter_message_carries_the_table_while_the_run_plays() {
    let mut p = playback("laser-power-grid.events.txt.gz");
    let mut c = Client::new();
    client_begin(&mut p, &mut c);
    let half = Ns(p.duration().0 / 3);
    play_to(&mut p, &mut c, half);
    let partial = c.meter.clone().unwrap().by_s.len();
    play_to(&mut p, &mut c, Ns(u64::MAX));
    let full = c.meter.clone().unwrap().by_s.len();
    assert!(partial < full && full == 5, "{partial} then {full}");
}

#[test]
fn a_mill_gets_no_dose_and_no_sheet() {
    let run = Run::new(
        machsim_core::Machine::generic_3axis(),
        events("laser-line.events.txt.gz"),
    )
    .unwrap();
    let p = Playback::recorded(&run)
        .unwrap()
        .with_sheet(Some(sheet("plywood-3mm")));
    assert!(p.laser().is_none());
    assert!(matches!(
        p.hello(),
        ServerMessage::Hello { sheet: None, .. }
    ));
}

// ---- golden: the new stream messages of format 12 -----------------------------------------------------------------------

#[test]
fn the_dose_messages_encode_as_the_golden_lines() {
    use machsim_core::dose::{MeterRow, Rect};
    use machsim_core::stream::encode_server;
    use machsim_core::{Joules, Mm, SpindleS, Watts};
    let delta = ServerMessage::DoseDelta {
        at_ns: Ns(1000),
        i0: 2,
        j0: 3,
        w: 2,
        h: 1,
        ujmm2: vec![13_333_000, 0],
    };
    let meter = ServerMessage::Meter {
        at_ns: Ns(2000),
        meter: Meter {
            beam_ns: Ns(500),
            energy_j: Joules(5.0),
            by_s: vec![MeterRow {
                s: SpindleS::whole(500),
                watts: Watts(5.0),
                time_ns: Ns(500),
                energy_j: Joules(5.0),
            }],
            travel: Some(Rect {
                x0: Mm(0.0),
                y0: Mm(0.0),
                x1: Mm(10.0),
                y1: Mm(5.0),
            }),
            marked: None,
            cut_area_mm2: machsim_core::Mm2(0.0),
        },
    };
    let warning = ServerMessage::Warning {
        at_ns: Ns(3),
        code: WarningCode::BeamOnStill,
        text: "t".to_owned(),
    };
    let text: String = [delta, meter, warning]
        .iter()
        .map(encode_server)
        .collect::<Vec<_>>()
        .join("\n");
    let golden =
        std::fs::read_to_string(crate::support::fixture_dir().join("stream12-dose.jsonl")).unwrap();
    assert_eq!(text.trim_end(), golden.trim_end());
}
