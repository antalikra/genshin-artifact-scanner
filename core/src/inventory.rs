//! Turns the raw inventory into a GOOD v3 document.
//! The conversion follows Irminsul's `player_data.rs` (MIT, see vendor/LICENSE-irminsul).

use std::collections::HashMap;

use anime_game_data::{AnimeGameData, Property, SkillType};
use auto_artifactarium::r#gen::protos::{AvatarInfo, Item};
use indexmap::IndexMap;

use crate::good;

const PROP_ASCENSION: u32 = 1002;
const PROP_LEVEL: u32 = 4001;

#[derive(Default)]
pub struct Inventory {
    pub items: Vec<Item>,
    pub characters: Vec<AvatarInfo>,
}

pub struct Export {
    pub good: good::Good,
    /// Artifacts and weapons missing from the bundled game tables (new patch).
    pub unknown: usize,
}

/// The game shows percentages with one decimal and the rest as whole numbers.
fn displayed(property: Property, value: f64) -> f32 {
    if property.is_percentage() {
        ((value * 10.).round() / 10.) as f32
    } else {
        value.round() as f32
    }
}

impl Inventory {
    pub fn export(&self, data: &AnimeGameData) -> Export {
        // Item guid -> GOOD key of the character wearing it.
        let mut worn_by: HashMap<u64, String> = HashMap::new();
        for avatar in &self.characters {
            if let Ok(name) = data.get_character(avatar.avatar_id) {
                let key = good::to_good_key(name);
                worn_by.extend(avatar.equip_guid_list.iter().map(|guid| (*guid, key.clone())));
            }
        }
        let location = |item: &Item| worn_by.get(&item.guid).cloned().unwrap_or_default();

        let mut good = good::Good {
            format: "GOOD".into(),
            version: 3,
            source: "ArtifactScanner".into(),
            characters: self.characters.iter().filter_map(|a| character(a, data)).collect(),
            artifacts: Vec::new(),
            weapons: Vec::new(),
            materials: HashMap::new(),
        };
        let mut unknown = 0;

        for item in &self.items {
            if item.has_material() {
                if let Ok(name) = data.get_material(item.item_id) {
                    good.materials.insert(good::to_good_key(name), item.material().count);
                }
            } else if item.has_equip() && item.equip().has_reliquary() {
                match artifact(item, location(item), data) {
                    Some(a) => good.artifacts.push(a),
                    None => unknown += 1,
                }
            } else if item.has_equip() && item.equip().has_weapon() {
                match weapon(item, location(item), data) {
                    Some(w) => good.weapons.push(w),
                    None => unknown += 1,
                }
            }
        }
        Export { good, unknown }
    }
}

fn artifact(item: &Item, location: String, data: &AnimeGameData) -> Option<good::Artifact> {
    let info = data.get_artifact(item.item_id).ok()?;
    let relic = item.equip().reliquary();

    // Every roll is a separate affix id: add them up per stat, in display order.
    let mut rolls: IndexMap<Property, (f64, f64)> = IndexMap::new();
    for id in &relic.append_prop_id_list {
        let affix = data.get_affix(*id).ok()?;
        rolls.entry(affix.property).or_insert((0., affix.value)).0 += affix.value;
    }
    let substats = rolls
        .into_iter()
        .map(|(property, (value, initial))| good::Substat {
            key: property.good_name().to_string(),
            value: displayed(property, value),
            initial_value: displayed(property, initial),
        })
        .collect();
    let unactivated_substats = relic
        .unactivated_prop_id_list
        .iter()
        .filter_map(|id| data.get_affix(*id).ok())
        .map(|affix| good::Substat {
            key: affix.property.good_name().to_string(),
            value: displayed(affix.property, affix.value),
            initial_value: displayed(affix.property, affix.value),
        })
        .collect();

    Some(good::Artifact {
        set_key: good::to_good_key(&info.set),
        slot_key: info.slot.good_name().to_string(),
        // The server counts artifact levels from 1.
        level: relic.level.saturating_sub(1),
        rarity: info.rarity,
        main_stat_key: data.get_property(relic.main_prop_id).ok()?.good_name().to_string(),
        location,
        lock: item.equip().is_locked,
        substats,
        total_rolls: relic.append_prop_id_list.len() as u32,
        astral_mark: relic.starred,
        elixir_crafted: !relic.elixer_choices.is_empty(),
        unactivated_substats,
    })
}

fn weapon(item: &Item, location: String, data: &AnimeGameData) -> Option<good::Weapon> {
    let info = data.get_weapon(item.item_id).ok()?;
    let weapon = item.equip().weapon();
    Some(good::Weapon {
        key: good::to_good_key(&info.name),
        level: weapon.level,
        ascension: weapon.promote_level,
        refinement: weapon.affix_map.values().next().copied().unwrap_or_default() + 1,
        location,
        lock: item.equip().is_locked,
    })
}

fn character(avatar: &AvatarInfo, data: &AnimeGameData) -> Option<good::Character> {
    // Trial characters and the third-person test avatars are not the player's.
    if avatar.avatar_type != 1
        || data.get_tps_avatar_id_female().ok() == Some(avatar.avatar_id)
        || data.get_tps_avatar_id_male().ok() == Some(avatar.avatar_id)
    {
        return None;
    }
    let level = avatar.prop_map.get(&PROP_LEVEL)?.val as u32;
    let ascension = avatar.prop_map.get(&PROP_ASCENSION).map_or(0, |p| p.val as u32);

    let mut talent = good::TalentLevel { auto: 1, skill: 1, burst: 1 };
    let mut element = None;
    for (id, level) in &avatar.skill_level_map {
        match data.get_skill_type(*id) {
            Ok(SkillType::Auto) => talent.auto = *level,
            Ok(SkillType::Skill) => talent.skill = *level,
            Ok(SkillType::Burst) => {
                talent.burst = *level;
                element = data.get_skill_element(*id).ok();
            }
            Err(_) => {}
        }
    }

    let mut key = good::to_good_key(data.get_character(avatar.avatar_id).ok()?);
    if key == good::TRAVELER_KEY
        && let Some(element) = element
    {
        key.push_str(element.as_ref());
    }
    Some(good::Character {
        key,
        level,
        constellation: avatar.talent_id_list.len() as u32,
        ascension,
        talent,
    })
}
