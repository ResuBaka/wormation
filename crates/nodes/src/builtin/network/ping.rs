use super::*;
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;

const UNAVAILABLE: &str = "ping_unavailable";

fn socket(addr: SocketAddr) -> std::io::Result<UdpSocket> {
    let protocol = if addr.is_ipv4() {
        Protocol::ICMPV4
    } else {
        Protocol::ICMPV6
    };
    let socket = Socket::new(Domain::for_address(addr), Type::DGRAM, Some(protocol))?;
    socket.set_nonblocking(true)?;
    UdpSocket::from_std(socket.into())
}

pub(super) async fn echo(c: &Check<'_>, addr: SocketAddr) -> Observation {
    exchange(c, addr, socket(addr)).await
}

pub(super) async fn exchange(
    c: &Check<'_>,
    addr: SocketAddr,
    socket: std::io::Result<UdpSocket>,
) -> Observation {
    let socket = socket.map_err(|_| UNAVAILABLE)?;
    let mut packet = [0u8; 24];
    packet[0] = if addr.is_ipv4() { 8 } else { 128 };
    packet[7] = 1;
    packet[8..].copy_from_slice(&rand::random::<[u8; 16]>());
    if addr.is_ipv4() {
        let mut sum = packet
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u32::from(u16::from_be_bytes(*p)))
            .sum::<u32>();
        while sum > 65535 {
            sum = (sum & 65535) + (sum >> 16);
        }
        packet[2..4].copy_from_slice(&(!(sum as u16)).to_be_bytes());
    }
    let start = Instant::now();
    if let Err(e) = socket.send_to(&packet, addr).await {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            return Err(UNAVAILABLE);
        }
        return c.negative("unreachable");
    }
    let mut reply = vec![0; MAX];
    loop {
        let Ok((len, source)) = socket.recv_from(&mut reply).await else {
            return c.negative("unreachable");
        };
        // Darwin datagram ICMP can include the IPv4 header.
        let offset = if addr.is_ipv4() && reply[0] >> 4 == 4 {
            usize::from(reply[0] & 15) * 4
        } else {
            0
        };
        if source.ip() == addr.ip()
            && len == offset + packet.len()
            && reply[offset] == if addr.is_ipv4() { 0 } else { 129 }
            && reply[offset + 1] == 0
            && reply[offset + 6..len] == packet[6..]
        {
            return Ok((
                "success",
                json!({"reachable":true,"rttMs":start.elapsed().as_millis() as u64}),
            ));
        }
    }
}
