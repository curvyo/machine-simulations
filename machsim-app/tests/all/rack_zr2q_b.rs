//! Spec zr2q part B criterion 21 in the scene: a slot stands empty while its tool is in the spindle, and the tool is back in its
//! slot with the `T` that brings the next one. The scene follows the firmware's `T` (ed3f criteria 25 and 26 unchanged).

use machsim_app::net::NetEvent;
use machsim_app::rack::RackSlot;
use machsim_core::changer::{ChangerKind, Rack, Slot};
use machsim_core::stream::{ChangerInfo, ServerMessage, Source};
use machsim_core::{Mm, Ns, ToolNumber};

use crate::support::{Harness, hello};

const S: u64 = 1_000_000_000;

/// A `Hello` of the atc router: six slots, no wait for a change.
fn atc_hello() -> ServerMessage {
    let mut message = hello(Source::Recorded, Some(60 * S), &[]);
    if let ServerMessage::Hello { changer, .. } = &mut message {
        *changer = ChangerInfo {
            kind: ChangerKind::Magazine,
            change_time_ns: Ns(0),
            slots: (1..=6)
                .map(|n| Slot {
                    slot: n,
                    tool: ToolNumber(n),
                })
                .collect(),
            rack: Some(Rack {
                x: Mm(150.0),
                y: Mm(380.0),
                z: Mm(0.0),
                pitch: Mm(50.0),
            }),
        };
    }
    message
}

fn tool(at: u64, number: u32) -> ServerMessage {
    ServerMessage::Tool {
        programmed: None,
        at_ns: Ns(at),
        tool: ToolNumber(number),
    }
}

/// The slots that are empty, by number.
fn empty(h: &mut Harness) -> Vec<u32> {
    h.app.update();
    let world = h.app.world_mut();
    let mut out: Vec<u32> = world
        .query::<&RackSlot>()
        .iter(world)
        .filter(|slot| !slot.present)
        .map(|slot| slot.slot)
        .collect();
    out.sort_unstable();
    out
}

#[test]
fn criterion_21_the_tool_in_the_spindle_leaves_its_slot_and_comes_back_with_the_next_tool() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(atc_hello());
    assert_eq!(
        empty(&mut h),
        Vec::<u32>::new(),
        "no tool in the spindle yet"
    );

    h.feed(tool(S, 1));
    assert_eq!(empty(&mut h), [1], "T1 in the spindle: slot 1 is empty");

    // The macro's moves (drop T1, pick T2) change nothing here: only the firmware's `T` does.
    assert_eq!(empty(&mut h), [1]);

    h.feed(tool(5 * S, 2));
    assert_eq!(
        empty(&mut h),
        [2],
        "T2 in the spindle: slot 2 is empty, T1 is in slot 1 again"
    );
}

#[test]
fn criterion_21_a_tool_of_no_slot_empties_none() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(atc_hello());
    h.feed(tool(S, 9));
    assert_eq!(empty(&mut h), Vec::<u32>::new());
}
