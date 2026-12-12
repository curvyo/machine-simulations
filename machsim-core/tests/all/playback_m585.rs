//! Spec m585 criteria 13 to 15 and 17 in the core: `Playback` with a stock sends `StockDelta` after the `Position`
//! that changed cells, the whole grid after a seek or to a late live client, and a client grid built from the
//! deltas equals the core's `StockRun` at every `Position`.

use machsim_core::cut::{StockRun, ToolTable};
use machsim_core::playback::Playback;
use machsim_core::stock::{CellRect, DEFAULT_CELL, Stock, StockBox};
use machsim_core::stream::{ClientMessage, ServerMessage, SpeedFactor, encode_server};
use machsim_core::{ClockRate, FirmwareEvent, Machine, Ns, Run, Um, parse_events};

use crate::support::{fixture, polyline_events};

const TICK: Ns = Ns(16_666_667);

fn default_stock() -> Stock {
    Stock::new(StockBox::default_box(), DEFAULT_CELL).unwrap()
}

fn fast_a() -> Vec<FirmwareEvent> {
    parse_events(
        &fixture("3axis-fast-a.events.txt.gz"),
        ClockRate::GRBLHAL_SIM,
    )
    .unwrap()
}

fn playback(events: Vec<FirmwareEvent>) -> Playback {
    let run = Run::new(Machine::generic_3axis(), events).unwrap();
    Playback::recorded(&run)
        .unwrap()
        .with_cutting(Some(default_stock()), ToolTable::new())
}

fn play_max(playback: &mut Playback) -> Vec<ServerMessage> {
    let mut out = playback.begin();
    out.extend(playback.handle(&ClientMessage::Speed {
        factor: SpeedFactor::Max,
    }));
    out.extend(playback.handle(&ClientMessage::Play));
    for _ in 0..100_000 {
        let batch = playback.advance(TICK);
        let ended = batch
            .iter()
            .any(|m| matches!(m, ServerMessage::Ended { .. }));
        out.extend(batch);
        if ended {
            return out;
        }
    }
    panic!("the run did not end");
}

/// A client's copy of the stock, built only from the messages.
struct ClientGrid(Stock);

impl ClientGrid {
    fn new() -> ClientGrid {
        ClientGrid(default_stock())
    }

    /// Applies a delta; checks that its border rows and columns each hold a changed cell (no bigger than needed).
    fn apply(&mut self, message: &ServerMessage, tight: bool) {
        let ServerMessage::StockDelta {
            i0,
            j0,
            w,
            h,
            heights_um,
            ..
        } = message
        else {
            panic!("not a delta: {message:?}");
        };
        let rect = CellRect {
            i0: *i0,
            j0: *j0,
            w: *w,
            h: *h,
        };
        let before = self.0.cells(rect).unwrap();
        if tight {
            let changed = |col: u32, row: u32| {
                let index = (row * w + col) as usize;
                before[index] != heights_um[index]
            };
            assert!((0..*w).any(|c| changed(c, 0)) && (0..*w).any(|c| changed(c, h - 1)));
            assert!((0..*h).any(|r| changed(0, r)) && (0..*h).any(|r| changed(w - 1, r)));
        }
        assert!(self.0.set_cells(rect, heights_um));
    }
}

#[test]
fn c13_deltas_follow_the_positions_and_rebuild_the_core_stock() {
    let events = fast_a();
    let mut playback = playback(events.clone());
    let ServerMessage::Hello { stock, .. } = playback.hello() else {
        panic!()
    };
    assert_eq!(stock.unwrap().flat_stock().unwrap(), default_stock());
    let messages = play_max(&mut playback);
    let mut grid = ClientGrid::new();
    let mut core = StockRun::new(&Machine::generic_3axis(), default_stock(), ToolTable::new());
    let mut fed = 0;
    let mut positions = 0;
    let mut deltas = 0;
    for (index, message) in messages.iter().enumerate() {
        match message {
            ServerMessage::StockDelta { at_ns, .. } => {
                let ServerMessage::Position {
                    at_ns: position_at, ..
                } = messages[index - 1]
                else {
                    panic!(
                        "a delta not directly after a Position: {:?}",
                        messages[index - 1]
                    );
                };
                assert_eq!(*at_ns, position_at);
                deltas += 1;
            }
            ServerMessage::Position { at_ns, .. } => {
                // The stock at a Position is the grid with the delta that directly follows it.
                if let Some(next @ ServerMessage::StockDelta { .. }) = messages.get(index + 1) {
                    grid.apply(next, true);
                }
                while fed < events.len() && events[fed].at() <= *at_ns {
                    core.apply(&events[fed]).unwrap();
                    fed += 1;
                }
                // A Position without a delta changed no cell: the equality holds there too.
                assert_eq!(grid.0.heights(), core.stock().heights(), "at {at_ns:?}");
                positions += 1;
            }
            _ => {}
        }
    }
    let mut whole = StockRun::new(&Machine::generic_3axis(), default_stock(), ToolTable::new());
    whole.feed(&events).unwrap();
    assert_eq!(grid.0.heights(), whole.stock().heights());
    assert_eq!(playback.stock().unwrap(), whole.stock());
    assert!(
        deltas > 10 && positions > deltas,
        "{deltas} deltas, {positions} positions"
    );
    let bytes: usize = messages
        .iter()
        .filter(|m| matches!(m, ServerMessage::StockDelta { .. }))
        .map(|m| encode_server(m).len() + 1)
        .sum();
    println!("{deltas} deltas, {bytes} bytes");
    assert!(bytes <= 8_000_000, "{bytes} bytes of deltas");
}

#[test]
fn c14_a_tick_that_cuts_two_far_corners_sends_their_bounding_rectangle() {
    // Two plunges 90 mm apart within one sample of simulated time.
    // The helper's steps are 1 us apart; a tenth of that puts the whole job (2.3 ms) into one 10 ms sample.
    let events: Vec<FirmwareEvent> = polyline_events(
        &[
            [5.0, 5.0, 0.0],
            [5.0, 5.0, -0.4],
            [5.0, 5.0, 0.0],
            [95.0, 55.0, 0.0],
            [95.0, 55.0, -0.4],
        ],
        1,
    )
    .into_iter()
    .map(|event| match event {
        FirmwareEvent::Step { at, axes, negative } => FirmwareEvent::Step {
            at: Ns(at.0 / 10),
            axes,
            negative,
        },
        other => other,
    })
    .collect();
    let mut playback = playback(events);
    let messages = play_max(&mut playback);
    let rects: Vec<CellRect> = messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::StockDelta { i0, j0, w, h, .. } => Some(CellRect {
                i0: *i0,
                j0: *j0,
                w: *w,
                h: *h,
            }),
            _ => None,
        })
        .collect();
    assert_eq!(rects.len(), 1, "{rects:?}");
    // From the cells around (5, 5) to those around (95, 55), radius 3 (cell 0.5: indexes 4..15 and 184..195, 104..115).
    assert_eq!(
        rects[0],
        CellRect {
            i0: 4,
            j0: 4,
            w: 192,
            h: 112
        }
    );
}

#[test]
fn c15_seek_sends_reset_the_whole_grid_at_t_and_then_the_path() {
    let events = fast_a();
    let duration = events.last().unwrap().at().0;
    for t in [0, duration / 3, duration / 2, duration] {
        let mut playback = playback(events.clone());
        playback.begin();
        let out = playback.handle(&ClientMessage::Seek {
            at_ns: i64::try_from(t).unwrap(),
        });
        assert!(matches!(out[0], ServerMessage::Reset { at_ns } if at_ns.0 == t));
        let ServerMessage::StockDelta {
            at_ns,
            i0: 0,
            j0: 0,
            w: 200,
            h: 120,
            heights_um,
        } = &out[1]
        else {
            panic!("second is not the whole grid: {:?}", out[1]);
        };
        assert_eq!(at_ns.0, t);
        let mut core = StockRun::new(&Machine::generic_3axis(), default_stock(), ToolTable::new());
        core.feed(
            &events
                .iter()
                .copied()
                .filter(|e| e.at().0 <= t)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(heights_um.as_slice(), core.stock().heights(), "t = {t}");
        if t == 0 {
            assert!(heights_um.iter().all(|h| *h == Um(0)));
        }
        // The outputs set at tick 0 (tool, spindle, coolant) come before the first position.
        assert!(
            out[2..]
                .iter()
                .find(|m| {
                    !matches!(
                        m,
                        ServerMessage::Tool { .. }
                            | ServerMessage::Spindle { .. }
                            | ServerMessage::Coolant { .. }
                    )
                })
                .is_some_and(|m| matches!(m, ServerMessage::Position { .. }))
        );
        assert!(
            out[2..]
                .iter()
                .all(|m| !matches!(m, ServerMessage::StockDelta { .. })),
            "the path after the grid has no deltas"
        );
    }
}

fn wire(messages: &[ServerMessage]) -> Vec<String> {
    messages.iter().map(encode_server).collect()
}

#[test]
fn c15_play_after_a_seek_repeats_the_run_byte_for_byte() {
    let mut playback = playback(fast_a());
    playback.begin();
    playback.handle(&ClientMessage::Speed {
        factor: SpeedFactor::Factor(10.0),
    });
    let mut first = wire(&playback.handle(&ClientMessage::Play));
    while playback.is_playing() {
        first.extend(wire(&playback.advance(TICK)));
    }
    let stock = playback.stock().unwrap().clone();
    playback.handle(&ClientMessage::Seek { at_ns: 0 });
    let mut second = wire(&playback.handle(&ClientMessage::Play));
    while playback.is_playing() {
        second.extend(wire(&playback.advance(TICK)));
    }
    assert!(first.iter().any(|l| l.contains("StockDelta")));
    assert_eq!(first, second);
    assert_eq!(playback.stock().unwrap(), &stock);
}

#[test]
fn c17_a_late_live_client_gets_the_grid_so_far_then_live_deltas() {
    let events = fast_a();
    let half = events.len() / 2;
    let live = || {
        Playback::live(Machine::generic_3axis())
            .with_cutting(Some(default_stock()), ToolTable::new())
    };
    let mut late = live();
    let mut out = late.catch_up_stock(&events[..half]);
    assert_eq!(out.len(), 1);
    let mut core = StockRun::new(&Machine::generic_3axis(), default_stock(), ToolTable::new());
    core.feed(&events[..half]).unwrap();
    let ServerMessage::StockDelta {
        w: 200,
        h: 120,
        heights_um,
        ..
    } = &out[0]
    else {
        panic!("{out:?}")
    };
    assert_eq!(heights_um.as_slice(), core.stock().heights());
    out.extend(late.begin());
    let history = late.push(&events[..half]).unwrap();
    assert!(
        history
            .iter()
            .all(|m| !matches!(m, ServerMessage::StockDelta { .. })),
        "the history adds no deltas"
    );
    let rest = late.push(&events[half..]).unwrap();
    assert!(
        rest.iter()
            .any(|m| matches!(m, ServerMessage::StockDelta { .. }))
    );
    let mut grid = ClientGrid::new();
    for message in out.iter().chain(&rest) {
        if matches!(message, ServerMessage::StockDelta { .. }) {
            grid.apply(message, false);
        }
    }
    core.feed(&events[half..]).unwrap();
    assert_eq!(grid.0.heights(), core.stock().heights());
    // Without a stock nothing is sent.
    let mut plain = Playback::live(Machine::generic_3axis());
    assert!(plain.catch_up_stock(&events[..half]).is_empty());
}

#[test]
fn c16_without_stock_there_is_no_stock_message() {
    let run = Run::new(Machine::generic_3axis(), fast_a()).unwrap();
    let mut plain = Playback::recorded(&run).unwrap();
    let ServerMessage::Hello { stock, tools, .. } = plain.hello() else {
        panic!()
    };
    assert!(stock.is_none() && tools.is_empty());
    let messages = play_max(&mut plain);
    assert!(
        messages
            .iter()
            .all(|m| !matches!(m, ServerMessage::StockDelta { .. }))
    );
    let mut none = Playback::recorded(&run)
        .unwrap()
        .with_cutting(None, ToolTable::new());
    assert_eq!(wire(&play_max(&mut none)), wire(&messages));
}
