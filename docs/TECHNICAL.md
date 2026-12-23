# Technical notes

[Türkçe](TEKNIK.md) · [Back to the introduction](../README.en.md)

## Building

You need Windows, [Rust](https://rustup.rs) (msvc) and the Visual Studio C++ build tools.

```powershell
cargo test
```

```powershell
./paketle.ps1
```

`paketle.ps1` builds the program and writes `Poe2Hermes.zip` with its SHA-256 file. Only the exe and the texts in `paket/` go into the zip, never your settings or cache.

## How it works

**Reading.** No game memory is read and no image recognition is used. Public tabs come from the official trade site with tab name, position and size. A single item is read through the game's own `Ctrl+C`.

**Prices.** poe.ninja for currency, runes, essences, omens, gems and uniques (every 30 minutes). Everything else through a `pathofexile.com/trade2` search: the cheapest listings with similar mods, without the outliers. Checking a stackable item with `Ctrl+D` also asks the site's bulk exchange.

**Rate limits.** The site's `X-Rate-Limit` headers are followed. So is a second limit found by measuring: a store of about 25 requests that refills at about 1.6 a minute. Order: price checks, your own searches, then counting and watches.

**Log.** Maps, zones and trade messages are read from `logs/Client.txt`, which the game writes itself.

**Writing into the game.** Each press pastes at most one chat line or search text.

**Loot filter.** Changes go to the top of the file between two marker lines. The previous version is kept in `cache/filtre-yedek`.

**Drawing.** The window, the in-game panels and the hideout scene are drawn on the CPU, without a graphics card, and only when something changes. The hideout itself is modelled and lit in Blender: `sanat/hideout.blend` is the scene, and `blender -b --factory-startup --python sanat/hideout.py -- hepsi` builds it from code and writes one light layer per object into `data/sahne`.

**Shortcuts.** The game reads the keyboard directly, so the `D` of `Ctrl+D` would also walk the character. While the game is in front, the program therefore catches its own shortcuts before the game sees them (`WH_KEYBOARD_LL`, `src/window.rs`). Every other key passes untouched and none is recorded. Some antivirus programs may find this suspicious in an unsigned program.

## Files

| Place | Contents |
|---|---|
| `config.toml` | Account name, league, starting settings |
| `cache/` | Settings, notes, ledger, history, price cache. Settings › Back up puts them into one file |
| `data/` | Game data and hideout pictures, built into the exe |

Mod data after a game patch: `poe2-hermes veri <folder>` in a development build renews `data/oyun.json`.

## Trying it without the game

In a development build, when `STASH_DENEME` points to a folder, the program reads filters and the log from there and writes nothing to the real game. `poe2-hermes dene steps.txt` uses the interface without a window and takes pictures; the steps are described at the top of `src/ui/trial.rs`.

## Known limits

- The program cannot tell whether your stash is open or which tab you switched to; choose the same tab in the window.
- In special tabs such as currency, prices show only in the list. Tabs with the same name are merged.
- On accounts with more than 100 public items some may be missing.
- The watch for new listings asks every few minutes. Instant live search needs a site login, so it is left out.
- The loot check assumes a single item and area level 80.
- The act 5 and 6 rewards come from a single source.

## Sources

Mod, base and area data: [RePoE](https://repoe-fork.github.io/poe2/) (MIT). Library licences are in `paket/LISANSLAR.txt`. PoE Overlay II and Scalpel were examined only to understand their features; none of their code or artwork is used.

No licence has been chosen yet for this project's own code.
