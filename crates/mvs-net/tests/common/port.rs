//! A port for a test's own relay or LAN host.

use std::net::{TcpListener, UdpSocket};

/// A port of 127.0.0.1 free for TCP and UDP alike, which a relay listens on both: Windows keeps ranges of ports for
/// itself for one of the two, so a port free for TCP can be refused for UDP.
pub fn free_port() -> u16 {
    for _ in 0..100 {
        let udp = UdpSocket::bind("127.0.0.1:0").expect("a port");
        let port = udp.local_addr().expect("an address").port();
        if TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    panic!("no port free for both TCP and UDP");
}
