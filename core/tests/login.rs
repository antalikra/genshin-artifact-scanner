//! A simulated phone logs in to a simulated game server through the real relay:
//! IP packets -> VPN interface -> UDP sockets -> KCP -> decryption -> GOOD.
//!
//! The list's field number and the command ids are made up on purpose: they
//! change with every game version and the scanner must not depend on them.

use std::collections::HashMap;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::{Duration, Instant};

use auto_artifactarium::crypto::{decrypt_command, new_key_from_seed};
use auto_artifactarium::cs_rand::Random;
use auto_artifactarium::r#gen::protos::{
    AvatarInfo, Equip, Item, Material, PacketHead, PropValue, Reliquary, Weapon,
};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use etherparse::{PacketBuilder, SlicedPacket, TransportSlice};
use protobuf::Message;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::{Pkcs1v15Encrypt, RsaPrivateKey, RsaPublicKey};
use scanner_core::engine::Engine;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;

const PHONE: ([u8; 4], u16) = ([10, 111, 0, 2], 40000);
const SERVER_SEED: u64 = 0x1234_5678_9abc_def0;
const LOGIN_TIME_MS: u64 = 1_797_900_000_000;
const CONVERSATION: u32 = 77;

/// The VPN interface: whole IP packets in both directions.
struct Interface {
    from_phone: mpsc::UnboundedReceiver<Vec<u8>>,
    to_phone: mpsc::UnboundedSender<Vec<u8>>,
}

impl AsyncRead for Interface {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        if let Some(packet) = ready!(self.from_phone.poll_recv(cx)) {
            buf.put_slice(&packet);
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Interface {
    fn poll_write(self: Pin<&mut Self>, _: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        let _ = self.to_phone.send(buf.to_vec());
        Poll::Ready(Ok(buf.len()))
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

fn varint(mut value: u64, out: &mut Vec<u8>) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn repeated(field: u64, entries: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for entry in entries {
        varint(field << 3 | 2, &mut out);
        varint(entry.len() as u64, &mut out);
        out.extend(entry);
    }
    out
}

fn command(id: u16, body: &[u8], key: &[u8]) -> Vec<u8> {
    let head = PacketHead { sent_ms: LOGIN_TIME_MS, ..Default::default() }.write_to_bytes().unwrap();
    let mut out = vec![0x45, 0x67];
    out.extend(id.to_be_bytes());
    out.extend((head.len() as u16).to_be_bytes());
    out.extend((body.len() as u32).to_be_bytes());
    out.extend(head);
    out.extend(body);
    out.extend([0x89, 0xAB]);
    decrypt_command(key, &mut out); // XOR: the same both ways
    out
}

/// Splits one message into KCP push segments in the game's flavour of the header.
fn kcp(message: &[u8], sequence: &mut u32) -> Vec<Vec<u8>> {
    let chunks: Vec<_> = message.chunks(1100).collect();
    chunks
        .iter()
        .enumerate()
        .map(|(i, chunk)| {
            let mut out = CONVERSATION.to_le_bytes().to_vec();
            out.extend(0xAAAA_AAAAu32.to_le_bytes()); // token
            out.push(81); // push
            out.push((chunks.len() - 1 - i) as u8);
            out.extend(1024u16.to_le_bytes());
            out.extend(0u32.to_le_bytes()); // timestamp
            out.extend(sequence.to_le_bytes());
            out.extend(0u32.to_le_bytes()); // acknowledged
            out.extend((chunk.len() as u32).to_le_bytes());
            out.extend(0u32.to_le_bytes()); // checksum
            out.extend(*chunk);
            *sequence += 1;
            out
        })
        .collect()
}

fn artifact(guid: u64, level: u32, affixes: &[u32]) -> Vec<u8> {
    let mut relic = Reliquary::new();
    relic.level = level + 1;
    relic.main_prop_id = 10007; // energy recharge
    relic.append_prop_id_list = affixes.to_vec();
    let mut equip = Equip::new();
    equip.is_locked = guid % 2 == 0;
    equip.set_reliquary(relic);
    let mut item = Item::new();
    item.item_id = 23575; // Emblem of Severed Fate, sands, 5 stars
    item.guid = guid;
    item.set_equip(equip);
    item.write_to_bytes().unwrap()
}

fn login_messages() -> Vec<Vec<u8>> {
    let keys: HashMap<u16, String> =
        serde_json::from_str(include_str!("../data/dispatch_keys.json")).unwrap();
    let dispatch = BASE64_STANDARD.decode(keys.values().next().unwrap()).unwrap();
    let private = RsaPrivateKey::from_pkcs1_pem(include_str!(
        "../../vendor/auto-artifactarium/keys/private_key_4.pem"
    ))
    .unwrap();
    let client_seed = Random::seeded(LOGIN_TIME_MS as i32).next_safe_uint64();
    let session = new_key_from_seed(client_seed ^ SERVER_SEED);

    let seed = RsaPublicKey::from(&private)
        .encrypt(&mut rand_core::OsRng, Pkcs1v15Encrypt, &SERVER_SEED.to_be_bytes())
        .unwrap();
    let token = repeated(11, &[BASE64_STANDARD.encode(seed).into_bytes()]);

    let mut items: Vec<Vec<u8>> = (0..2000)
        .map(|i| artifact(1000 + i, 20, &[501204, 501224, 501023, 501062, 501204, 501204, 501224, 501224, 501224]))
        .collect();
    let mut catch = Weapon::new();
    catch.level = 90;
    catch.promote_level = 6;
    catch.affix_map.insert(113415, 4);
    let mut equip = Equip::new();
    equip.set_weapon(catch);
    let mut weapon = Item::new();
    weapon.item_id = 13415;
    weapon.guid = 5000;
    weapon.set_equip(equip);
    items.push(weapon.write_to_bytes().unwrap());
    let mut wit = Item::new();
    wit.item_id = 104003;
    wit.guid = 5001;
    wit.set_material(Material { count: 321, ..Default::default() });
    items.push(wit.write_to_bytes().unwrap());
    // An artifact from a future patch must be counted, not break the export.
    let mut future = Item::parse_from_bytes(&artifact(6000, 0, &[501204])).unwrap();
    future.item_id = 99_999_999;
    items.push(future.write_to_bytes().unwrap());

    let mut raiden = AvatarInfo::new();
    raiden.avatar_id = 10000052;
    raiden.guid = 1;
    raiden.avatar_type = 1;
    raiden.equip_guid_list = vec![1000, 5000];
    raiden.talent_id_list = vec![1, 2];
    raiden.skill_level_map = HashMap::from([(10521, 1), (10522, 9), (10525, 10)]);
    for (id, val) in [(4001, 90), (1002, 6)] {
        raiden.prop_map.insert(id, PropValue { type_: id, val, ..Default::default() });
    }

    vec![
        command(111, &token, &dispatch),
        command(222, &repeated(5, &vec![b"some other list".to_vec(); 40]), &session),
        command(333, &repeated(9, &items), &session),
        command(444, &repeated(13, &[raiden.write_to_bytes().unwrap()]), &session),
    ]
}

#[test]
fn login_through_the_relay_exports_the_inventory() {
    let (phone_tx, from_phone) = mpsc::unbounded_channel();
    let (to_phone, mut phone_rx) = mpsc::unbounded_channel();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(UdpSocket::bind("127.0.0.1:22101")).unwrap();
    let mut engine = Engine::start(move || Ok(Interface { from_phone, to_phone })).unwrap();
    assert!(engine.export().is_none());

    let from_phone_packet = |payload: &[u8]| {
        let mut packet = Vec::new();
        PacketBuilder::ipv4(PHONE.0, [127, 0, 0, 1], 64)
            .udp(PHONE.1, 22101)
            .write(&mut packet, payload)
            .unwrap();
        packet
    };
    let mut handshake = vec![0, 0, 0, 0xFF];
    handshake.resize(20, 0);

    let sent: Vec<Vec<u8>> = runtime.block_on(async {
        phone_tx.send(from_phone_packet(&handshake)).unwrap();
        let mut buf = [0; 2048];
        let (len, relay) = server.recv_from(&mut buf).await.unwrap();
        assert_eq!(&buf[..len], handshake, "the server gets the phone's datagram unchanged");

        let mut sequence = 0;
        let segments: Vec<_> =
            login_messages().iter().flat_map(|message| kcp(message, &mut sequence)).collect();
        for segment in &segments {
            server.send_to(segment, relay).await.unwrap();
            // Loopback has a small buffer and no flow control.
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        segments
    });

    // The phone must receive exactly what the server sent.
    for expected in &sent {
        let packet = runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(5), phone_rx.recv()).await })
            .expect("a datagram was lost")
            .unwrap();
        let parsed = SlicedPacket::from_ip(&packet).unwrap();
        let Some(TransportSlice::Udp(udp)) = parsed.transport else { panic!("not UDP") };
        assert_eq!((udp.source_port(), udp.destination_port()), (22101, PHONE.1));
        assert_eq!(udp.payload(), expected);
    }

    let deadline = Instant::now() + Duration::from_secs(60);
    let status = loop {
        let status: serde_json::Value = serde_json::from_str(&engine.status()).unwrap();
        if status["ready"] == true {
            break status;
        }
        assert!(Instant::now() < deadline, "not decoded: {status}");
        std::thread::sleep(Duration::from_millis(20));
    };
    println!("{status}");
    assert_eq!(status["artifacts"], 2000);
    assert_eq!(status["unknown"], 1);
    assert_eq!(status["trouble"], serde_json::Value::Null);

    engine.stop();
    let good: serde_json::Value = serde_json::from_str(&engine.export().unwrap()).unwrap();
    assert_eq!(good["format"], "GOOD");
    let first = &good["artifacts"][0];
    println!("{first}");
    assert_eq!(first["setKey"], "EmblemOfSeveredFate");
    assert_eq!(first["slotKey"], "sands");
    assert_eq!(first["mainStatKey"], "enerRech_");
    assert_eq!((&first["level"], &first["rarity"]), (&20.into(), &5.into()));
    assert_eq!(first["location"], "RaidenShogun");
    assert_eq!(first["lock"], true);
    assert_eq!(good["artifacts"][1]["location"], "");
    assert_eq!(good["artifacts"][1]["lock"], false);
    let substat = |key: &str| {
        first["substats"].as_array().unwrap().iter().find(|s| s["key"] == key).unwrap()["value"]
            .as_f64()
            .unwrap()
    };
    assert!((substat("critRate_") - 11.7).abs() < 0.01); // 3 x 3.89
    assert!((substat("critDMG_") - 31.1).abs() < 0.01); // 4 x 7.77
    assert_eq!(substat("hp"), 269.);

    let weapon = &good["weapons"][0];
    assert_eq!((&weapon["key"], &weapon["refinement"]), (&"TheCatch".into(), &5.into()));
    assert_eq!(weapon["location"], "RaidenShogun");
    assert_eq!(good["materials"]["HerosWit"], 321);
    let raiden = &good["characters"][0];
    assert_eq!((&raiden["level"], &raiden["constellation"]), (&90.into(), &2.into()));
    assert_eq!((&raiden["talent"]["skill"], &raiden["talent"]["burst"]), (&9.into(), &10.into()));
}

/// The server half alone, for trying the app in an emulator, where this PC is
/// 10.0.2.2: `cargo test -p scanner-core --test login serve -- --ignored`
#[test]
#[ignore = "waits for an emulator"]
fn serve_one_login() {
    let server = std::net::UdpSocket::bind("127.0.0.1:22101").unwrap();
    let mut buf = [0; 2048];
    let (len, relay) = server.recv_from(&mut buf).unwrap();
    println!("handshake of {len} bytes");
    let mut sequence = 0;
    for segment in login_messages().iter().flat_map(|message| kcp(message, &mut sequence)) {
        server.send_to(&segment, relay).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("sent {sequence} segments");
}
