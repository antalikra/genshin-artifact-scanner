# Genshin Artifact Scanner for Android

**English** | [Русский](README.ru.md)

Export your whole Genshin Impact inventory **on your phone**, straight into [Genshin Optimizer](https://frzyc.github.io/genshin-optimizer/). No PC, no root, no typing artifacts in by hand.

Log in to the game once. The app reads artifacts, weapons, characters and materials from the login data and saves a GOOD file that Genshin Optimizer imports. There is no screen recording and no tapping through the inventory, so thousands of artifacts take no longer than ten.

**[Download the APK](https://github.com/antalikra/genshin-artifact-scanner/releases/latest)** (Android 10 or newer)

<img src="assets/screenshot.en.png" width="300" alt="The app's main screen: a Start button and three steps">

The app follows the phone's language: English, 简体中文, 繁體中文, 日本語, 한국어, Español, Português, Français, Deutsch, Bahasa Indonesia, Tiếng Việt, Русский, Українська. Found a clumsy translation? Please open an issue.

## How to use

1. Install the APK. Android warns about an unknown source because the app is not from a store.
2. Close Genshin Impact completely.
3. Tap **Start** and allow the VPN. The game opens by itself.
4. Enter the world and wait. When everything is read, a notification says "The file is ready".
5. The file `genshin_<date>.json` is now in **Downloads**. **Open the folder** in the notification or in the app takes you there. Tap **Stop**.
6. In Genshin Optimizer open Settings → Upload and choose the file.

By default Genshin Optimizer deletes weapons and artifacts that are not in the imported file. Untick "Delete weapons/artifacts not in import" if you don't want that.

## Is it safe?

You don't have to take my word for it: all the code is here.

- **Why a VPN?** It is the only way for an Android app to see another app's traffic without root. The VPN is local: there is no VPN server. Only the game goes through it, and its traffic is passed on unchanged to the servers it was going to. See [`relay.rs`](core/src/relay.rs).
- **What leaves the phone?** Nothing except the game's own traffic. The app has no server, analytics or ads. The export stays in your Downloads folder.
- **What about my password?** The app only decodes the connection to the game server. Signing in to your account uses HTTPS, which the app passes on without decrypting.
- **Does it change the game?** No. It doesn't touch the game's files, memory or traffic.
- **Can I be banned?** I don't know of any bans for reading your own inventory, but HoYoverse does not officially allow third-party tools. Use it at your own risk.

Prefer not to trust a ready-made APK? [Build it yourself](#building).

## Problems

| What you see | What to do |
|---|---|
| Waiting for the game, or it could not read the login | Close the game completely (swipe it away) and start again from the app |
| New items skipped | They came with a new game version. Update the app |
| The encryption key has changed | Update the app |
| My other VPN turned off | Android allows one VPN at a time. Turn it back on after the scan |

If it still doesn't work, [open an issue](https://github.com/antalikra/genshin-artifact-scanner/issues) with a screenshot of the app. The screen shows counters only, no account data.

## How it works

The app is a small Kotlin shell around a Rust core:

1. `relay` passes the game's packets between the local VPN and the network and hands a copy to the decoder.
2. `decoder` reassembles and decrypts the copy.
3. `finder` recognises the inventory by its content, not by message numbers, which change with every game version.
4. `inventory` writes the GOOD v3 file.

| Folder | Contents |
|---|---|
| `core` | The Rust core and its tests |
| `android` | The Android app |
| `gamedata` | Updates the bundled game tables |
| `vendor` | Modified third-party libraries |

## Building

You need Windows with PowerShell 7, JDK 17, Android SDK 36 with an NDK, Gradle 8.9 and stable Rust. Set `JAVA_HOME` and `ANDROID_HOME`, then:

```powershell
./build.ps1
```

To test the core against a simulated game server:

```powershell
cargo test -p scanner-core
```

After a game update, run `cargo run -p gamedata` and rebuild to add the new sets, characters and weapons.

## License

[MIT](LICENSE). Third-party code in `vendor` keeps its own MIT licenses, included next to it.

This is an unofficial fan project, not affiliated with HoYoverse. Genshin Impact is a trademark of its owner.
