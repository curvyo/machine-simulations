//! Tester's black-box acceptance test of spec mr92 part A criterion 8: `machsim-server --events` plays the recorded
//! 3-axis run on the Volksfräse VF1 (`db:unclephil-volksfraese-vf1`) and the client gets `Ended`. Written from the spec.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use machsim_core::stream::ServerMessage;

use crate::support::{Server, fixture, scratch};

#[test]
fn c8_vf1_plays_the_3axis_recording_to_ended() {
    let dir = scratch("mr92a-vf1");
    let events = fixture("3axis-lines.events.txt.gz");
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--machine",
            "db:unclephil-volksfraese-vf1",
        ],
    );
    let mut client = server.connect();
    client.max_and_play();
    let messages = client.until_ended();
    assert!(
        matches!(messages.last(), Some(ServerMessage::Ended { .. })),
        "the last message is not Ended"
    );
}
