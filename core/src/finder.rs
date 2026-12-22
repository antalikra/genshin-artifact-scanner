//! Recognises the inventory and character lists by their content.
//!
//! Every game version reshuffles command ids and the outer field number of
//! these lists, while the entries themselves (`Item`, `AvatarInfo`) keep their
//! layout. So we ignore ids: any repeated field whose entries parse as items or
//! characters that exist in the game tables is what we are after.

use std::collections::HashMap;

use anime_game_data::AnimeGameData;
use auto_artifactarium::r#gen::protos::{AvatarInfo, Item};
use protobuf::Message;

/// A login inventory always has more entries than this; reward pop-ups don't.
const MIN_ITEMS: usize = 10;
/// Character property: level.
const PROP_LEVEL: u32 = 4001;

/// Length-delimited top-level fields, grouped by field number. `None` if the
/// bytes are not a well-formed protobuf message.
fn repeated_fields(mut data: &[u8]) -> Option<HashMap<u64, Vec<&[u8]>>> {
    fn varint(data: &mut &[u8]) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = data.split_first()?;
            *data = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
    fn take<'a>(data: &mut &'a [u8], len: usize) -> Option<&'a [u8]> {
        let (head, rest) = data.split_at_checked(len)?;
        *data = rest;
        Some(head)
    }

    let mut fields: HashMap<u64, Vec<&[u8]>> = HashMap::new();
    while !data.is_empty() {
        let tag = varint(&mut data)?;
        if tag >> 3 == 0 {
            return None;
        }
        match tag & 7 {
            0 => {
                varint(&mut data)?;
            }
            1 => {
                take(&mut data, 8)?;
            }
            2 => {
                let len = usize::try_from(varint(&mut data)?).ok()?;
                fields.entry(tag >> 3).or_default().push(take(&mut data, len)?);
            }
            5 => {
                take(&mut data, 4)?;
            }
            _ => return None,
        }
    }
    Some(fields)
}

/// The largest list for which nearly every entry passes `check`.
fn best_list<T: Message>(
    body: &[u8],
    min_len: usize,
    check: impl Fn(&T) -> bool,
) -> Option<Vec<T>> {
    repeated_fields(body)?
        .into_values()
        .filter(|entries| entries.len() >= min_len)
        .filter_map(|entries| {
            let total = entries.len();
            // Cheap rejection before parsing thousands of entries.
            let sample_ok = entries
                .iter()
                .take(20)
                .filter(|e| T::parse_from_bytes(e).is_ok_and(|m| check(&m)))
                .count();
            if sample_ok * 2 < total.min(20) {
                return None;
            }
            let valid: Vec<T> = entries
                .iter()
                .filter_map(|e| T::parse_from_bytes(e).ok())
                .filter(&check)
                .collect();
            (valid.len() * 10 >= total * 8).then_some(valid)
        })
        .max_by_key(Vec::len)
}

pub fn find_items(body: &[u8], data: &AnimeGameData) -> Option<Vec<Item>> {
    let looks_owned =
        |i: &Item| i.item_id != 0 && i.guid != 0 && (i.has_equip() || i.has_material() || i.has_furniture());
    let items = best_list::<Item>(body, MIN_ITEMS, looks_owned)?;

    // The ids must mean something, otherwise it is a lookalike message. After a
    // patch some ids are new, so half is enough.
    let (mut known, mut checked) = (0, 0);
    for item in &items {
        let id = item.item_id;
        if item.has_equip() {
            checked += 1;
            known += usize::from(data.get_artifact(id).is_ok() || data.get_weapon(id).is_ok());
        } else if item.has_material() {
            checked += 1;
            known += usize::from(data.get_material(id).is_ok());
        }
    }
    (checked > 0 && known * 2 >= checked).then_some(items)
}

pub fn find_characters(body: &[u8], data: &AnimeGameData) -> Option<Vec<AvatarInfo>> {
    let looks_owned =
        |a: &AvatarInfo| a.avatar_id != 0 && a.guid != 0 && a.prop_map.contains_key(&PROP_LEVEL);
    let avatars = best_list::<AvatarInfo>(body, 1, looks_owned)?;
    let known = avatars
        .iter()
        .filter(|a| data.get_character(a.avatar_id).is_ok())
        .count();
    (known * 2 >= avatars.len()).then_some(avatars)
}
