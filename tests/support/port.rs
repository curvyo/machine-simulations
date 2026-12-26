//! A loopback port that stays ours for the life of the test process.
//!
//! Included by the integration tests of several crates with `#[path = "..."] mod port;`. A port chosen by binding and
//! closing a socket is free for a moment only: between the closing and the bind of the program under test another
//! process can take it. Here the socket stays bound and never listens, with `SO_REUSEADDR`: nobody else can bind the
//! port, no `bind(0)` returns it and no outgoing connection uses it as its own port, while the program under test (a
//! std `TcpListener`, a Python server that sets `SO_REUSEADDR`) binds and listens on it as it would on a free port.

#![allow(dead_code)]

use std::net::{Ipv4Addr, SocketAddrV4};
use std::os::fd::OwnedFd;
use std::sync::Mutex;

use rustix::net;

/// The reserved sockets of this process; they close when it ends.
static HELD: Mutex<Vec<OwnedFd>> = Mutex::new(Vec::new());

/// A free port on 127.0.0.1, reserved for this process until it ends.
pub fn free_port() -> u16 {
    let socket = net::socket(net::AddressFamily::INET, net::SocketType::STREAM, None).unwrap();
    net::sockopt::set_socket_reuseaddr(&socket, true).unwrap();
    net::bind(&socket, &SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = SocketAddrV4::try_from(net::getsockname(&socket).unwrap())
        .unwrap()
        .port();
    HELD.lock().unwrap().push(socket);
    port
}
