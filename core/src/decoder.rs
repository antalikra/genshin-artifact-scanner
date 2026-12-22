//! Game datagrams in, GOOD document out.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use anime_game_data::AnimeGameData;
use anyhow::{Context, Result};
use auto_artifactarium::{
    ConnectionPacket, GameCommand, GamePacket, GameSniffer, PacketDirection, Trouble,
};
use base64::prelude::*;
use flate2::read::GzDecoder;
use serde::Serialize;

use crate::finder;
use crate::inventory::Inventory;

static GAME_DATA: &[u8] = include_bytes!("../data/game_data.json.gz");
static DISPATCH_KEYS: &[u8] = include_bytes!("../data/dispatch_keys.json");

/// What the app shows. Contains no account data, so it is safe to share.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Progress {
    /// Datagrams exchanged with the game server.
    pub packets: u64,
    /// Messages decrypted.
    pub messages: u64,
    pub artifacts: usize,
    pub weapons: usize,
    pub materials: usize,
    pub characters: usize,
    /// Artifacts and weapons too new for the bundled tables.
    pub unknown: usize,
    /// Both the items and who wears them are in: the export is complete.
    pub ready: bool,
    /// Machine-readable reason why decoding is stuck, if it is.
    pub trouble: Option<String>,
}

pub struct Decoder {
    data: AnimeGameData,
    sniffer: GameSniffer,
    inventory: Inventory,
    /// A login started and has not brought any list yet.
    new_login: bool,
    pub progress: Progress,
}

fn load_dispatch_keys() -> Result<HashMap<u16, Vec<u8>>> {
    let keys: HashMap<u16, String> = serde_json::from_slice(DISPATCH_KEYS)?;
    keys.into_iter()
        .map(|(id, key)| Ok((id, BASE64_STANDARD.decode(key)?)))
        .collect()
}

fn new_sniffer() -> Result<GameSniffer> {
    let keys = load_dispatch_keys().context("dispatch keys")?;
    Ok(GameSniffer::new().set_initial_keys(keys))
}

impl Decoder {
    pub fn new() -> Result<Self> {
        Ok(Self {
            data: AnimeGameData::new_from_reader(GzDecoder::new(GAME_DATA)).context("game tables")?,
            sniffer: new_sniffer()?,
            inventory: Inventory::default(),
            new_login: true,
            progress: Progress::default(),
        })
    }

    /// Feeds one UDP payload. Returns the new export when the inventory changed.
    pub fn datagram(&mut self, direction: PacketDirection, payload: Vec<u8>) -> Option<String> {
        self.progress.packets += 1;

        // The packet parser indexes into data from the network; a malformed
        // datagram must not take the app (and the game's connection) down.
        let sniffer = &mut self.sniffer;
        let packet = match catch_unwind(AssertUnwindSafe(|| {
            sniffer.receive_payload(direction, payload)
        })) {
            Ok(packet) => packet,
            Err(_) => {
                self.sniffer = new_sniffer().ok()?;
                self.progress.trouble = Some("parser_panic".into());
                return None;
            }
        };
        if !self.progress.ready {
            self.progress.trouble = self.sniffer.trouble.map(describe);
        }

        match packet? {
            GamePacket::Connection(ConnectionPacket::HandshakeRequested) => {
                self.new_login = true;
                None
            }
            GamePacket::Connection(_) => None,
            GamePacket::Commands(commands) => {
                let mut changed = false;
                for command in &commands {
                    changed |= self.command(command);
                }
                if changed { self.export() } else { None }
            }
        }
    }

    fn command(&mut self, command: &GameCommand) -> bool {
        self.progress.messages += 1;
        let Some(body) = command.proto_data.get(command.header_len as usize..) else {
            return false;
        };
        // Later, smaller lists are changes made while playing, not the inventory.
        if let Some(items) = finder::find_items(body, &self.data) {
            self.start_login();
            if items.len() >= self.inventory.items.len() {
                self.inventory.items = items;
                return true;
            }
        } else if let Some(characters) = finder::find_characters(body, &self.data) {
            self.start_login();
            if characters.len() >= self.inventory.characters.len() {
                self.inventory.characters = characters;
                return true;
            }
        }
        false
    }

    /// Drops the previous login's lists once a new login brings its first one
    /// (it may be another account). A login that brings nothing keeps the old data.
    fn start_login(&mut self) {
        if std::mem::take(&mut self.new_login) {
            self.inventory = Inventory::default();
        }
    }

    fn export(&mut self) -> Option<String> {
        let export = self.inventory.export(&self.data);
        let p = &mut self.progress;
        p.artifacts = export.good.artifacts.len();
        p.weapons = export.good.weapons.len();
        p.materials = export.good.materials.len();
        p.characters = export.good.characters.len();
        p.unknown = export.unknown;
        p.ready = !self.inventory.items.is_empty() && !self.inventory.characters.is_empty();
        if self.inventory.items.is_empty() {
            return None;
        }
        serde_json::to_string(&export.good).ok()
    }
}

fn describe(trouble: Trouble) -> String {
    match trouble {
        Trouble::UnknownDispatchKey(version) => format!("unknown_key:{version}"),
        Trouble::SessionKeyNotFound => "session_key".into(),
        Trouble::SessionKeyLost => "session_lost".into(),
        Trouble::Decompression => "decompression".into(),
    }
}
