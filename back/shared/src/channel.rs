//! Where the channel is: the loopback port the back listens on and the front connects to (PROTOCOL.md). The
//! back's side of it (single instance, text commands, handing the front's connection over) is the app's
//! channel.rs.

use std::net::{Ipv4Addr, SocketAddr};

pub const PORT: u16 = 48623;

/// The channel's address on a loopback port (the app's own is PORT).
pub fn loopback(port: u16) -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, port))
}
