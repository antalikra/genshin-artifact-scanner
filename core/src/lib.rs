//! Reads the player's inventory from the game's own login traffic on Android,
//! without root and without touching the game, and exports it as GOOD.
//!
//! `relay` passes traffic through the local VPN -> `decoder` decrypts the copy
//! -> `finder` spots the inventory -> `inventory` writes the GOOD document.

pub mod decoder;
pub mod engine;
mod finder;
pub mod good;
mod inventory;
pub mod relay;

#[cfg(unix)]
pub mod tun;

#[cfg(target_os = "android")]
mod android;
