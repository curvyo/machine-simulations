//! A scene app without window, fed by a channel, and message builders.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};

use bevy::prelude::*;
use bevy::transform::TransformPlugin;
use machsim_app::model::Sim;
use machsim_app::net::NetEvent;
use machsim_app::scene::{Inbox, Outbox, ScenePlugin};
use machsim_core::stream::{
    AxisTravel, ClientMessage, Control, MachineInfo, ServerMessage, Source, SpeedFactor,
};
use machsim_core::{Mm, Ns};

pub struct Harness {
    pub app: App,
    pub events: Sender<NetEvent>,
    pub sent: Receiver<ClientMessage>,
}

impl Harness {
    pub fn new() -> Harness {
        let (events, inbox) = mpsc::channel();
        let (outbox, sent) = mpsc::channel();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .insert_resource(Sim::new(PathBuf::from("/run/test/machsim.sock")))
            .insert_resource(Inbox(Mutex::new(inbox)))
            .insert_resource(Outbox(outbox))
            .add_plugins(ScenePlugin);
        app.update();
        Harness { app, events, sent }
    }

    pub fn feed(&mut self, message: ServerMessage) {
        self.events.send(NetEvent::Message(message)).unwrap();
        self.app.update();
    }

    pub fn event(&mut self, event: NetEvent) {
        self.events.send(event).unwrap();
        self.app.update();
    }

    pub fn sim(&self) -> &Sim {
        self.app.world().resource::<Sim>()
    }

    pub fn sent(&self) -> Vec<ClientMessage> {
        self.sent.try_iter().collect()
    }

    /// The tool tip in the scene, after transform propagation.
    pub fn tip(&mut self) -> Vec3 {
        self.app.update();
        let world = self.app.world_mut();
        world
            .query_filtered::<&GlobalTransform, With<machsim_app::scene::Tool>>()
            .single(world)
            .unwrap()
            .translation()
    }

    pub fn translation<C: Component>(&mut self) -> Vec3 {
        self.app.update();
        let world = self.app.world_mut();
        world
            .query_filtered::<&GlobalTransform, With<C>>()
            .single(world)
            .unwrap()
            .translation()
    }
}

pub fn hello(source: Source, duration: Option<u64>, controls: &[Control]) -> ServerMessage {
    ServerMessage::Hello {
        machine_facts: None,
        sender: None,
        run: None,
        controllers: Vec::new(),
        programs: machsim_core::stream::Programs::default(),
        job: machsim_core::job::JobInfo::default(),
        live: None,
        format_version: 18,
        source,
        machine: MachineInfo {
            kind: machsim_core::MachineKind::Mill,
            laser: None,
            phantom_z: false,
            table: machsim_core::Machine::generic_3axis().table(),
            switches: Vec::new(),
            name: "generic-3axis".to_owned(),
            axes: [(0.0, 300.0), (0.0, 200.0), (-100.0, 0.0)]
                .map(|(min, max)| AxisTravel {
                    min: Mm(min),
                    max: Mm(max),
                })
                .to_vec(),
        },
        duration_ns: duration.map(Ns),
        controls: controls.to_vec(),
        stock: None,
        tools: Vec::new(),
        config: machsim_core::stream::ConfigNames::default(),
        available: machsim_core::stream::Available::default(),
        changer: machsim_core::stream::ChangerInfo::from(&machsim_core::changer::Changer::default()),
        material: None,
        warnings: Vec::new(),
        probes: machsim_core::probe::Probes::default(),
        program: None,
        sheet: None,
        library: None,
        machine_tools: None,
    }
}

pub const ALL: [Control; 4] = [Control::Play, Control::Pause, Control::Speed, Control::Seek];

pub fn recorded_hello() -> ServerMessage {
    hello(Source::Recorded, Some(60_000_000_000), &ALL)
}

pub fn position(at: u64, x: f64, y: f64, z: f64) -> ServerMessage {
    ServerMessage::Position {
        at_ns: Ns(at),
        x: Mm(x),
        y: Mm(y),
        z: Mm(z),
    }
}

pub fn state(playing: bool, speed: SpeedFactor, at: u64) -> ServerMessage {
    ServerMessage::State {
        playing,
        speed,
        at_ns: Ns(at),
    }
}

/// The default stock of spec m585: X 0..100, Y 0..60, Z -20..0, 200 x 120 cells of 0.5 mm.
pub fn default_stock_info() -> machsim_core::stream::StockInfo {
    machsim_core::stream::StockInfo {
        x0: Mm(0.0),
        y0: Mm(0.0),
        x1: Mm(100.0),
        y1: Mm(60.0),
        top_z: Mm(0.0),
        bottom_z: Mm(-20.0),
        cell: Mm(0.5),
        nx: 200,
        ny: 120,
    }
}

/// A recorded `Hello` with a stock and a tool table.
pub fn stock_hello(
    stock: Option<machsim_core::stream::StockInfo>,
    tools: Vec<machsim_core::stream::ToolInfo>,
) -> ServerMessage {
    let ServerMessage::Hello {
        format_version,
        source,
        machine,
        duration_ns,
        controls,
        ..
    } = recorded_hello()
    else {
        unreachable!()
    };
    ServerMessage::Hello {
        machine_facts: None,
        sender: None,
        run: None,
        controllers: Vec::new(),
        programs: machsim_core::stream::Programs::default(),
        job: machsim_core::job::JobInfo::default(),
        live: None,
        format_version,
        source,
        machine,
        duration_ns,
        controls,
        stock,
        tools,
        config: machsim_core::stream::ConfigNames::default(),
        available: machsim_core::stream::Available::default(),
        changer: machsim_core::stream::ChangerInfo::from(&machsim_core::changer::Changer::default()),
        material: None,
        warnings: Vec::new(),
        probes: machsim_core::probe::Probes::default(),
        program: None,
        sheet: None,
        library: None,
        machine_tools: None,
    }
}
