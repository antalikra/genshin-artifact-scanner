//! Passes the game's traffic between the VPN interface and the real network,
//! handing a copy of the game server's datagrams to the decoder.
//!
//! Only the game is routed into the VPN, so the sockets opened here (they
//! belong to our app) go straight to the network and need no `protect()`.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use auto_artifactarium::PacketDirection;
use ipstack::{IpStack, IpStackConfig, IpStackStream, IpStackUdpStream, TcpConfig, TcpOptions};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::mpsc::UnboundedSender;

pub const MTU: u16 = 1500;
/// UDP ports of the game servers.
const GAME_PORTS: std::ops::RangeInclusive<u16> = 22101..=22102;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const TCP_IDLE: Duration = Duration::from_secs(600);
const UDP_IDLE: Duration = Duration::from_secs(120);

pub type Datagram = (PacketDirection, Vec<u8>);

#[derive(Default)]
pub struct Traffic {
    pub tcp: AtomicU64,
    pub udp: AtomicU64,
    pub game: AtomicU64,
    pub failed: AtomicU64,
}

/// Runs until the VPN interface is closed.
pub async fn run<D>(device: D, tap: UnboundedSender<Datagram>, traffic: Arc<Traffic>) -> io::Result<()>
where
    D: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut tcp = TcpConfig::default();
    tcp.timeout = TCP_IDLE;
    tcp.options = Some(vec![TcpOptions::MaximumSegmentSize(MTU - 40)]);
    let mut config = IpStackConfig::default();
    config.mtu(MTU).map_err(io::Error::other)?;
    config.udp_timeout(UDP_IDLE);
    config.with_tcp_config(tcp);
    let mut stack = IpStack::new(config, device);

    loop {
        match stack.accept().await.map_err(io::Error::other)? {
            IpStackStream::Tcp(mut inner) => {
                traffic.tcp.fetch_add(1, Relaxed);
                let traffic = traffic.clone();
                tokio::spawn(async move {
                    let remote = inner.peer_addr();
                    match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(remote)).await {
                        Ok(Ok(mut outer)) => {
                            let _ = outer.set_nodelay(true);
                            let _ = tokio::io::copy_bidirectional(&mut inner, &mut outer).await;
                        }
                        _ => {
                            traffic.failed.fetch_add(1, Relaxed);
                        }
                    }
                    let _ = inner.shutdown().await;
                });
            }
            IpStackStream::Udp(inner) => {
                traffic.udp.fetch_add(1, Relaxed);
                let is_game = GAME_PORTS.contains(&inner.peer_addr().port());
                if is_game {
                    traffic.game.fetch_add(1, Relaxed);
                }
                let tap = is_game.then(|| tap.clone());
                let traffic = traffic.clone();
                tokio::spawn(async move {
                    if relay_udp(inner, tap).await.is_err() {
                        traffic.failed.fetch_add(1, Relaxed);
                    }
                });
            }
            // Ping and the like: the game works without them.
            IpStackStream::UnknownTransport(_) | IpStackStream::UnknownNetwork(_) => {}
        }
    }
}

async fn relay_udp(
    mut inner: IpStackUdpStream,
    tap: Option<UnboundedSender<Datagram>>,
) -> io::Result<()> {
    let remote = inner.peer_addr();
    let local: SocketAddr = if remote.is_ipv4() {
        (Ipv4Addr::UNSPECIFIED, 0).into()
    } else {
        (Ipv6Addr::UNSPECIFIED, 0).into()
    };
    let outer = UdpSocket::bind(local).await?;
    outer.connect(remote).await?;

    let copy = |direction, payload: &[u8]| {
        if let Some(tap) = &tap {
            let _ = tap.send((direction, payload.to_vec()));
        }
    };
    let mut up = vec![0; usize::from(u16::MAX)];
    let mut down = vec![0; usize::from(u16::MAX)];
    let mut empty_reads = 0;
    loop {
        tokio::select! {
            read = inner.read(&mut up) => match read {
                // An empty datagram, or a closed stream if it keeps happening.
                Ok(0) => {
                    empty_reads += 1;
                    if empty_reads > 8 {
                        return Ok(());
                    }
                }
                Ok(len) => {
                    empty_reads = 0;
                    copy(PacketDirection::Sent, &up[..len]);
                    // A lost datagram is normal for UDP: the game resends it.
                    let _ = outer.send(&up[..len]).await;
                }
                Err(_) => return Ok(()), // idle for too long
            },
            received = outer.recv(&mut down) => match received {
                Ok(len) => {
                    copy(PacketDirection::Received, &down[..len]);
                    inner.write_all(&down[..len]).await?;
                }
                // "Port unreachable" for an earlier datagram, or the network is
                // switching: keep the flow, but don't spin on the error.
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            },
        }
    }
}
