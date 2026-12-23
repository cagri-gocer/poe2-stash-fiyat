<p align="center"><a href="README.md">Türkçe</a> · <b>English</b></p>

<p align="center"><img src="docs/img/hideout.png" alt="The hideout home screen of PoE 2 Hermes" width="900"></p>

<h1 align="center">PoE 2 Hermes</h1>

<p align="center">Price checks, stash value, trading, map tracking and more for Path of Exile 2, in one program.<br>
One exe, no installer, no ads, never asks for a password. Written entirely in Rust.</p>

<p align="center"><a href="https://github.com/cagri-gocer/poe2-hermes/releases/latest"><b>⬇ Download the latest version</b></a> · Windows 10/11</p>

## What does it do for you?

- **Point at an item in the game and press `Ctrl+D`:** its price, mod tiers and similar items for sale show up over the game. Change the modifiers searched for and their min/max and press **Search**; the other modifiers and the filters are one click away. When buying currency, type how many you want and it shows whom to buy from and how many from each.
- **See how many divines your stash is worth:** it counts your public tabs and writes the prices over the items in the game.
- **Sell with less typing:** an incoming offer becomes a card over the game; invite, open trade, say thanks.
- **Keep track of your maps:** maps per hour, average time, deaths, and how many divines an hour your stash grew.

| | |
|---|---|
| ![Price check](docs/img/fiyat.png) | ![Stash](docs/img/stash.png) |
| ![Trade](docs/img/ticaret.png) | ![Maps](docs/img/harita.png) |
| ![Market](docs/img/piyasa.png) | ![Loot filter](docs/img/filtre.png) |

<p align="center"><img src="docs/img/panel.png" alt="The price and listings panel over the game" width="900"></p>

<p align="center"><img src="docs/img/teklif.png" alt="Offers over the game" height="330"> &nbsp; <img src="docs/img/cark.png" alt="Command wheel" height="330"></p>

## Installation

1. Download **Poe2Hermes.zip** from the [latest release](https://github.com/cagri-gocer/poe2-hermes/releases/latest).
2. Right-click the zip and choose **Extract All**. Do not run it from inside the zip.
3. Open **poe2-hermes.exe**.
4. If Windows says it "protected your PC": this appears because the program has no digital signature. If you downloaded it from this page, choose **More info › Run anyway**.
5. A short introduction asks for the language, your account name (`Name#1234`) and the keys. It never asks for a password.

Two game settings are needed: the game language must be **English**, and the display mode **Windowed Fullscreen** or **Windowed**.

**To update,** copy the files from the new zip over the old ones; your settings stay. If there is a `stash-fiyat.exe` in the folder, the old name of the program, you can delete it.

**To remove it**

1. If you changed your loot filter with the program, choose **Loot filter › Changed by me › Remove all my rules**; otherwise the section it wrote stays in your filter. The backups of the filter are in the program's folder (`cache/filtre-yedek`) and are deleted with it.
2. If you turned on starting with Windows, turn it off in Settings.
3. Close the program and delete its folder. It leaves no files elsewhere; if you chose another folder for recordings, your videos stay there.

## Your first five minutes

1. Start the game, point at an item and press **Ctrl+D**.
2. To count your stash, make a tab **public** in the game but **do not set a price**. Items without a price are not for sale; they still show on the trade site, so you may get an offer.
3. Wait a few minutes, choose **Stash › Refresh from the site** in the program and click the tab.
4. Open the same tab in the game: the prices are on the items.
5. Hold **F2**: the command wheel opens. Release over a slice.

## Keys

| Key | What it does |
|---|---|
| `Ctrl+D` | Price, listings and filters for the item under the cursor (`Esc` closes) |
| `Alt+E` | Same as `Ctrl+D`. Left to PoE Overlay II while that is running; choose in Settings which one gets it |
| `Ctrl+Shift+D` | Brings the window to the front |
| `Ctrl+Shift+W` | Opens the item's poe2db page |
| `Ctrl+Shift+F` | Looks for the item in your stash |
| `F5` | Go to your hideout |
| `Ctrl+Shift+R` | Saves the last seconds as a video (while recording is on) |
| Hold `F2` / `F3` / `F4` / `Ctrl+F2` | Wheels for commands, stash searches, notes and pages |
| `Ctrl+K` (in the window) | Search everything; also does sums such as `2 div + 300 ex` |

Items you looked at in the last three minutes are listed at the bottom of the panel, dearest first.

All of them can be changed or turned off in **Settings**. They work only while the game is in front.

## Pages

At first the menu shows only the pages used often; Campaign, Loot filter, Mods, Replays and Notes are under **More**.

| Page | What is in it |
|---|---|
| **Hideout** | The home screen. Every object is a tool; its light and label show how that tool is doing |
| **Stash** | Value of your tabs, item list, value over time, prices over the items in the game |
| **Price check** | Price range and how reliable it is, changing the mods searched for, listings, copying a price note |
| **Item search** | Searching the trade site, saved searches and folders, share codes, a watch for new listings |
| **Market** | poe.ninja prices, 7-day change, favourites, price alarms, currency converter |
| **Trades** | Offers, ready answers, sounds, a ledger of what you earned, Discord notices if you want them |
| **Maps** | Session summary, the trail of your maps, days played, where your time went |
| **Replays** | Your last seconds saved as a video when you die or press a key (off until you turn it on) |
| **Loot filter** | Valuable items your filter hides and cheap ones it shows, fixed with one click |
| **Regex** | Stash search text for waystones, tablets, relics and gear |
| **Mods** | The mods an item can have, with their tiers |
| **Campaign** | The way act by act, permanent rewards, your act times |
| **Notes** | Notes and pictures that can be pinned over the game |

Prices come from the newest league; if you play in another one, choose it in the title of the price panel in the game or under **Settings › League and price search**. Hardcore and Standard are in the list too.

The program speaks Turkish and English. It follows Windows at first; change it under **Settings › Language and size**.

## Is it safe?

- It does not read the game's memory or move your mouse. It changes no game files, with one exception: your loot filter, if you ask it to.
- One press sends at most one command to the game. It never sends a message by itself.
- If you change your loot filter with it, it makes a backup first and writes only its own section.
- It asks for no password and no site cookie.
- GGG does not approve third-party tools; you use it at your own risk.

### What it reads

- **The clipboard:** when you press the key it has the game copy the item, reads the text and puts back what was there.
- **The game's log** (`Client.txt`): for maps, deaths and trade messages.
- **Your loot filter,** and which one is chosen.
- **The game's window and the names of running programs:** to find where the game is, and to leave `Alt+E` to PoE Overlay II while that is running.
- **The keyboard:** while the game is in front it catches only its own shortcuts; it does not record what you press. It uses a Windows keyboard hook for this, which some antivirus programs may flag.
- **The game's picture and sound:** only if you turn recording on. The videos stay on your computer.

### What it sends, and where

| Place | What goes there |
|---|---|
| `pathofexile.com` | Searches: the item's name, base, mods and the league. Your account name, to read your stash |
| `poe.ninja` | The name of the league; the price list comes back |
| The game's picture server | The addresses of item pictures |
| `github.com` | The question for a new version (can be turned off) |
| Discord | Only if you turn it on, to your own channel: the buyer's name, the item, the price and their note |

Your account name goes only to `pathofexile.com`. No usage statistics are collected.

### Check your download

The program is not signed, so Windows and sometimes antivirus programs may warn about it. To see that your file is the one that was published, run this in PowerShell in the folder it is in:

```powershell
Get-FileHash Poe2Hermes.zip
```

The SHA-256 it prints has to match the one on the release page (capital letters make no difference). This shows that the file was not damaged or changed; it does not replace a digital signature.

## Common questions

**Ctrl+D does nothing.** Is the game in English and in Windowed Fullscreen? If the game runs as administrator, run this program as administrator too.

**My tab is not in the list.** The tab has to be public and must not be empty. It takes a few minutes to reach the site, sometimes longer.

**Why are rare items counted so slowly?** The trade site accepts few questions: 10 items take a few minutes, 40 a little over half an hour. What may be dear is counted first, and with **Count first** you can choose the order yourself; the total and "Sell these first" fill while it counts. It goes on as long as the program is open; currency and uniques come at once. Later counts are much shorter, because prices are kept for 6 to 24 hours. Items with low tiers, which are probably cheap, are not looked up and show "?"; **Look them up anyway** counts them too.

**Are the prices exact?** Prices of rares are estimates based on the cheapest similar listings. Look at the confidence shown with them.

**The prices sit a little above the items.** If the tab is in a folder, tick "The tab is inside a folder".

## Report a problem

Choose **Settings › Copy problem report** in the program, then [report it here](https://github.com/cagri-gocer/poe2-hermes/issues/new/choose). Your account name is not in the report. Hide your name if it shows in a screenshot.

## For developers

Building, how it works and known limits: [docs/TECHNICAL.md](docs/TECHNICAL.md)

<sub>This project is not affiliated with or endorsed by Grinding Gear Games. Path of Exile is a trademark of Grinding Gear Games.</sub>
