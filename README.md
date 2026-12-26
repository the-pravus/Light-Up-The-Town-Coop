<div align="center">

<img src="docs/media/banner_coop_v120.png" alt="LUTT-Coop v1.2.0" width="100%">

<h1>LUTT-Coop</h1>

<p><strong>Decorate Bellflower together!</strong><br>
A <strong>2 to 8 player Steam & LAN co-op mod</strong>, full <strong>Community Patch QoL</strong>, and <strong>Controls Remapper</strong> for <em>Light Up The Town</em>.<br>
Drops in as a single Rust <code>winhttp.dll</code> with separate co-op saves so your single-player town stays untouched.</p>

<p>
  <a href="https://github.com/the-pravus/Light-Up-The-Town-Coop/releases/tag/v1.2.0"><img src="https://img.shields.io/badge/Release-v1.2.0-fbbf24?style=for-the-badge&labelColor=0f172a" alt="Release v1.2.0"></a>
  <img src="https://img.shields.io/badge/Game-v1.2.1-38bdf8?style=for-the-badge&labelColor=0f172a" alt="Game v1.2.1">
  <img src="https://img.shields.io/badge/Players-2_to_8_(Steam_%26_LAN)-2dd4bf?style=for-the-badge&labelColor=0f172a" alt="2 to 8 Players Steam and LAN"><br>
  <img src="https://img.shields.io/badge/Windows_%26_Steam_Deck-Supported-60a5fa?style=for-the-badge&labelColor=0f172a" alt="Windows and Steam Deck">
  <img src="https://img.shields.io/badge/macOS-Bottle_Guide-818cf8?style=for-the-badge&labelColor=0f172a" alt="macOS Bottle Guide">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Source--Available-94a3b8?style=for-the-badge&labelColor=0f172a" alt="Source-Available License"></a>
</p>

<p>
  <a href="https://github.com/the-pravus/Light-Up-The-Town-Coop/releases/latest"><img src="docs/media/btn_download.svg" alt="Download v1.2.0 for Windows and Mac" width="340"></a>
  &nbsp;&nbsp;
  <a href="https://github.com/the-pravus/Light-Up-The-Town-Coop/releases/download/v1.2.0/LUTT-Coop-v1.2.0-Trailer.mp4"><img src="docs/media/btn_trailer.svg" alt="Watch 39s Co-op Trailer" width="256"></a>
</p>

<p>
  <a href="#whats-inside"><strong>What's Inside</strong></a> &bull;
  <a href="#showcase"><strong>Showcase</strong></a> &bull;
  <a href="#quick-install"><strong>Quick Install</strong></a> &bull;
  <a href="#hosting-sandbox-saves"><strong>Hosting &amp; Saves</strong></a> &bull;
  <a href="#controls-display-sync"><strong>Controls &amp; Sync</strong></a> &bull;
  <a href="#faq"><strong>FAQ</strong></a> &bull;
  <a href="#building-from-source"><strong>Build</strong></a> &bull;
  <a href="#credits"><strong>Credits</strong></a>
</p>

</div>

<br>

<a id="whats-inside"></a>

<p align="center">
  <img src="docs/media/hdr_whats_inside.svg" alt="What's Inside v1.2.0" width="100%">
</p>

**LUTT-Coop (`v1.2.0`)** brings together 2 to 8 player Steam and LAN co-op (protocol `v3`), the full five-tab **Community Patch** settings window, decorating tools, and the Night-Sky Controls Remapper for *Light Up The Town* (`v1.2.1`, Steam AppID `3419910`, BuildID `27616768`, compatible with `v1.2.0` BuildID `27239059`, UE `5.4.4-35576357`).

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/media/card_coop_multiplayer.png" alt="Four friends decorating Bellflower Elementary School at night with synced string lights" width="100%">
      <h3>2 to 8 Player Steam &amp; LAN Co-op</h3>
      <p><em>Decorate together online or on a local network over protocol <code>v3</code>.</em></p>
      <ul>
        <li>Syncs all 66 decorations (including <code>v1.2.1</code> Gold Tinsel), 36 outfits, custom colors, cable physics, and 21 town areas.</li>
        <li>Invite friends with 6-character Steam Room Codes, Steam overlay invites, or encrypted LAN discovery.</li>
        <li>Includes automatic Steam Host Migration, Vote-to-Skip cutscenes, shared shops, and isolated co-op worlds.</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <img src="docs/media/card_decorating_controls.png" alt="Community Patch Decoration Picker drawer with 66 styles and decorating tools" width="100%">
      <h3>Decorating QoL &amp; Controls</h3>
      <p><em>Faster string lighting, blueprints, and a full input remapper.</em></p>
      <ul>
        <li>Right-docked Decoration Picker (66 styles) with search, category filters, favorites, and recent picks.</li>
        <li>Scroll-wheel cable tension, Flush Wall Align, 90-degree rotations, bulb colors, 64-step Redo, and <code>.luttbp.json</code> blueprints.</li>
        <li>134-action Night-Sky Controls Remapper with clickable KB+M, Xbox Series, PS5 DualSense, and Switch Pro diagrams.</li>
      </ul>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/media/card_performance_mac.png" alt="Community Patch Display and Performance tab with Vanilla Stock default and laptop presets" width="100%">
      <h3>Performance, Fixes &amp; Display</h3>
      <p><em>Vanilla-faithful defaults plus laptop scaling and steady menus.</em></p>
      <ul>
        <li>Starts at <code>DGIM=0</code> (Vanilla Stock) with 6 presets (Vanilla, Balanced, Laptop, Low iGPU, Mac, Custom), TSR scaling, and Ultrawide Vert+.</li>
        <li>Adds a 4-channel audio mixer, Snow Reticles, Photo Mode controls, rolling GVAS backups, and a uniform 11-button Pause menu.</li>
        <li>Includes 8 vanilla bugfixes and an organic achievement progress check that watches real save state and pauses on creative slots.</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <img src="docs/media/card_starlight_flight.png" alt="Players flying over Bellflower Elementary School at night with glowing star trails" width="100%">
      <h3>Sandbox, Time of Day &amp; Flight</h3>
      <p><em>Creative hangout tools controlled by the Host and co-op moderators.</em></p>
      <ul>
        <li>Grant coins, fill zone cheer, unlock items across the party, summon everyone, and toggle Free Shopping or Unlimited Lights.</li>
        <li>Switch neighborhood Time of Day between Auto, Day, Evening, Night (including <code>TutHome</code> Night), and Snowy.</li>
        <li>Personal per-player Starlight Flight with optional Gold, Silver, RGB, or Plain trails synced to friends.</li>
      </ul>
    </td>
  </tr>
</table>

<details>
<summary><strong>Full 5-tab Community Patch settings reference (<code>Saved\CoopMod\qol.toml</code>)</strong></summary>

Settings save under `%LOCALAPPDATA%\LightUpTheTown\Saved\CoopMod\qol.toml`. If you previously used `Saved\CommunityPatch\qol.toml`, the mod copies your settings over on first launch without touching the old file or overwriting an existing `CoopMod\qol.toml`.

#### Tab 1: `DISPLAY & PERF`

| Group | Settings |
| --- | --- |
| Display & Framerate | Window Mode (Vanilla, Fullscreen, Borderless, Windowed), Resolution, Apply Display Mode (15s Revert Check), Lock Saved Mode on Launch, VSync, Gameplay FPS Cap, Main Menu FPS Cap, Ultrawide Aspect (Off, Auto &gt;1.85, Always Vert+), Field of View (60 to 110 degrees) |
| Graphics & Laptop Scaling | Presets (Vanilla, Balanced, Laptop, Low iGPU, Mac, Custom), TSR Upscale Mode (Native 100%, Quality 67%, Balanced 58%, Perf 50%, Custom), Render Scale, Anti-Aliasing (TSR, TAA, FXAA, Off), Sharpening, Volumetric Fog, Fog Scattering (SSFS), Snow Particles, Lumen Global Illum (Vanilla Stock `DGIM=0` default, Lumen Fast, Lumen Full, Lumen Ultra-Low, Off), Reflections (Lumen or SSR), Shadows, Distance, Virtual Shadows, Motion Blur, Restore Vanilla Defaults |

#### Tab 2: `VISUALS & AUDIO`

| Group | Settings |
| --- | --- |
| Camera, HUD & Snow Reticle | Remember Camera View, Preferred View Mode (Vanilla, Cinematic, 3rd Person, 1st Person, 2.5D Iso), Reset Camera View, Hide HUD Now / Show HUD Now, HUD Scale, Subtitle Scale, Snow Reticle Style (Ring Outline, Dot Halo, Crosshair, Diamond, Star Pip, Bracket, Hidden), Reticle Color (White, Gold, Sky, Mint, Coral, Lilac), Reticle Scale, Photo Mode Controls (Free-Cam Speed, Aperture f-stop, Exposure Bias, Vignette, Bloom, Camera Roll, Hide HUD in Photo Mode) |
| Audio & Focus Mixer | Master Volume, Music Volume, Sound Effects, Dialogue Volume, Mute When Window Unfocused, Sync Intro Video Volume, Stop Looping Footsteps, Reapply Audio Levels Now |

#### Tab 3: `DECO & SAVES`

| Group | Settings |
| --- | --- |
| Decorating Tools & Blueprints | Open Decoration Picker Drawer (66 styles: All, String, Wall, Roof, Tree; search, favorites, 8 recents), Allow Picker Drawer, Scroll Cable Tension, Flush Wall Align, Quick 90-Degree Rotate (Pitch 90, Yaw 90, Roll 90), Tighter Cable (-), Looser Cable (+), Bulb Density (0.5x to 2.0x), bulb spacing down to 5.0 cm, custom RGB bulb colors in `deco_meta.json`, Redo (up to 64 steps), Saved Blueprints (`.luttbp.json`, up to 2,048 items, 6 per tick) |
| Rolling Backups & Save Slots | Rolling Save Backups, Backup Interval, Keep Recent Backups (1 to 15), Back Up Saves Now, Save Slots create and switch (Main Menu only) |

#### Tab 4: `FIXES`

| Group | Settings |
| --- | --- |
| 8 Gameplay & Input Fixes | Block V-Key Fullscreen Toggle, Fix Pause Menu Stick Drift, Pause World When Paused (Solo), Keep Cursor Inside Window, Auto-Clear Stuck Help Tips, Fix Cable Slack Lock, Repair Unlit Bulbs After Load, Allow Solo Cutscene Skip, plus Dismiss Tips, Unstuck, and Skip Cutscene buttons |
| Achievement Progress Check | Watches real save state and trigger volumes for `10-coins`, `07-finish`, `03-maze` (Overlooked), and `04-garden` (Secret Garden) with `CacheAchievements` retry backoff. No unlock buttons; pauses automatically on Creative Used slots or zones where flight was used. |

#### Tab 5: `CREATIVE & FLIGHT`

| Group | Settings |
| --- | --- |
| Creative Safety & Time of Day | Enable / Disable Creative Tools on This Slot (creates a backup ZIP first), Slot Status badge (Vanilla Clean or Creative Used), Neighborhood Time of Day (Auto, Day, Evening, Night including `TutHome` Night, and Snowy outside cutscenes and loading screens) |
| Flight & Sandbox Utilities | Starlight Flight Trail (Off, Gold, Silver, RGB, Plain), Free Shopping, Unlimited Lights, Walk Speed on foot (100% to 200%), Jump Boost on foot (100% to 150%), +1,000 Coins, Fill Cheer Meter, Unlock All Decor, Unlock All Outfits, Unlock All Towns |

</details>

<a id="showcase"></a>

<p align="center">
  <img src="docs/media/hdr_showcase.svg" alt="See It In Action" width="100%">
</p>

<div align="center">

### Synced 4-Player Decorating
<sub>Four friends stringing multicolor, neon, icy blue, and warm white lights under the Aurora Borealis.</sub>

<p><img src="docs/media/showcase_coop_gameplay.webp" alt="Four friends decorating Bellflower Elementary School at night under the Aurora Borealis" width="760"></p>

<table width="100%">
  <tr>
    <td width="50%" align="center" valign="top">
      <h3>Night-Sky Lobby &amp; Room Codes</h3>
      <sub>Title Screen, Steam Room Codes, and Pause Co-op hub.</sub>
      <p><img src="docs/media/showcase_coop_lobby.webp" alt="Walkthrough of the Title Screen, Night-Sky Multiplayer Lobby, and Pause Co-op menu" width="100%"></p>
    </td>
    <td width="50%" align="center" valign="top">
      <h3>Starlight Flight Trails</h3>
      <sub>Optional Gold, Silver, and RGB sparkle trails above school.</sub>
      <p><img src="docs/media/showcase_starlight_flight.webp" alt="Three players flying past Bellflower Elementary School with Gold, Silver, and RGB trails" width="100%"></p>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center" valign="top">
      <h3>Cutscene Vote-to-Skip</h3>
      <sub>Night-Sky vote pill synced across every connected player.</sub>
      <p><img src="docs/media/showcase_cutscene_vote.webp" alt="Synchronized story cutscene with Night-Sky Vote-to-Skip pill" width="100%"></p>
    </td>
    <td width="50%" align="center" valign="top">
      <h3>Controls Remapper</h3>
      <sub>134 actions with clickable KB+M and controller diagrams.</sub>
      <p><img src="docs/media/showcase_controls_remapper.webp" alt="Night-Sky Constellation Controls Remapper cycling KB+M, Xbox, PS5, and Switch Pro diagrams" width="100%"></p>
    </td>
  </tr>
</table>

<p>Want the full walkthrough with audio? <a href="https://github.com/the-pravus/Light-Up-The-Town-Coop/releases/download/v1.2.0/LUTT-Coop-v1.2.0-Trailer.mp4"><strong>Watch or download the 39-second Co-op trailer (MP4)</strong></a>.</p>

</div>

<a id="quick-install"></a>

<p align="center">
  <img src="docs/media/hdr_install.svg" alt="Quick Install" width="100%">
</p>

Grab the release files from the [**v1.2.0 Release**](https://github.com/the-pravus/Light-Up-The-Town-Coop/releases/tag/v1.2.0) page. `v1.2.0` uses co-op protocol `v3`, so everyone in your lobby needs `v1.2.0` to play together.

### Option 1: Windows Installer (`LUTT-Coop-Setup.exe`)

1. Close *Light Up The Town* if it is open.
2. Download `LUTT-Coop-Setup.exe` from Releases.
3. Run it offline. It needs no admin prompt and already carries `winhttp.dll` inside.
4. Click **Install Co-op Mod** (or **Update**). It locates your Steam install via Registry, `libraryfolders.vdf`, and `appmanifest_3419910.acf`, checks the stock `LightUpTheTown-Win64-Shipping.exe` SHA-256 hash, saves a read-only ZIP backup of your solo `*.sav` files into `%LOCALAPPDATA%\LightUpTheTown\Saved\CoopMod\Backups\`, and copies `winhttp.dll` into place.
5. Click **Launch Light Up The Town** or start the game through Steam.

<details>
<summary><strong>Command-line flags for LUTT-Coop-Setup.exe</strong></summary>

```powershell
# Print install status as JSON (or use --verify to exit 4 on an untested EXE)
LUTT-Coop-Setup.exe --status --json
LUTT-Coop-Setup.exe --verify --json

# Silent install and move legacy UE4SS loader files into _disabled_mods/
LUTT-Coop-Setup.exe --install --silent --disable-legacy

# Install to a custom Steam library path
LUTT-Coop-Setup.exe --install --path "D:\SteamLibrary\steamapps\common\Light Up The Town"

# Silent uninstall (removes winhttp.dll)
LUTT-Coop-Setup.exe --uninstall --silent
```

Flags: `--install`, `--uninstall`, `--verify`, `--status`, `--version`, `--help`, `--game-dir <DIR>` (`--path`), `--dll <FILE>`, `--quiet` (`--silent`), `--force`, `--disable-legacy`, `--save-dir <DIR>`, `--backup-dir <DIR>`, `--json`.

</details>

### Option 2: Drag-and-Drop ZIP (`LUTT-Coop-v1.2.0.zip`)

1. Close *Light Up The Town*.
2. Open your Steam install folder (usually `C:\Program Files (x86)\Steam\steamapps\common\Light Up The Town\`).
3. Extract `LUTT-Coop-v1.2.0.zip` into that folder so `winhttp.dll` sits next to `LightUpTheTown-Win64-Shipping.exe`:

```text
Light Up The Town\
  └── LightUpTheTown\
        └── Binaries\
              └── Win64\
                    ├── LightUpTheTown-Win64-Shipping.exe
                    └── winhttp.dll
```

4. Launch *Light Up The Town* through Steam.

### Option 3: Steam Deck & Linux (Proton)

1. Extract `LUTT-Coop-v1.2.0.zip` into your *Light Up The Town* install directory using the same layout (`LightUpTheTown/Binaries/Win64/winhttp.dll`).
2. In Steam, open **Light Up The Town -> Properties -> General -> Launch Options** and add:

```bash
WINEDLLOVERRIDES="winhttp=n,b" %COMMAND%
```

3. Launch normally. Steam P2P, Pause Sandbox, the Controls Remapper, and 16:10 Steam Deck layouts work right away.

> [!IMPORTANT]
> **macOS note:** `tools/macos/install-mac.command` is a Wine bottle helper, not a native Mac port. It has not been tested on physical Mac hardware yet and changes nothing on Windows. Back up your bottle and solo saves before running it.

<details>
<summary><strong>Option 4: macOS Setup Guide (CrossOver, Whisky, Kegworks, GPTK)</strong></summary>

1. **Get the helper script and DLL:** Grab `tools/macos/install-mac.command` from this repository (or the release archive) alongside `winhttp.dll` from `LUTT-Coop-v1.2.0.zip`.
2. **Run from Finder or Terminal:** Right-click `tools/macos/install-mac.command`, choose **Open**, and confirm the Gatekeeper prompt, or run:

```bash
bash tools/macos/install-mac.command --dll ./winhttp.dll
```

   Add `--d3dmetal` to write `preset = "D3DMetalMac"` into `Saved/CoopMod/qol.toml` (other flags: `--game-dir`, `--force`, `--uninstall`, `--help`).

3. **Point to a custom bottle if needed:** The script checks CrossOver, Whisky, Kegworks, Wineskin, and `~/.wine`. For another path, pass `--game-dir`:

```bash
GAME="$HOME/Library/Application Support/CrossOver/Bottles/Steam"
GAME="$GAME/drive_c/Program Files (x86)/Steam/steamapps/common/Light Up The Town"
bash tools/macos/install-mac.command --dll ./winhttp.dll --d3dmetal --game-dir "$GAME"
```

4. **What gets updated:** It checks the game executable with `shasum -a 256`, backs up any existing `winhttp.dll`, saves a timestamped copy of your bottle's `user.reg`, and adds `"winhttp"="native,builtin"` under `[Software\\Wine\\DllOverrides]`.
5. **D3DMetal vs `-dx11`:** Start with D3DMetal enabled and Steam Launch Options empty. If you see shader stutters, dark skies, or Lumen glitches, add `-dx11` to the game's Steam Launch Options inside the bottle.
6. **Uninstall on Mac:** Run `bash tools/macos/install-mac.command --uninstall`. It removes `winhttp.dll`, restores any saved backup, and keeps your saves intact.

</details>

### Uninstalling

- **Windows:** Close the game and run `LUTT-Coop-Setup.exe --uninstall` (or click **Uninstall**), or delete `LightUpTheTown\Binaries\Win64\winhttp.dll`.
- **Steam Deck & Linux:** Delete `winhttp.dll` and clear the `WINEDLLOVERRIDES` launch option.
- **macOS:** Run `bash tools/macos/install-mac.command --uninstall`.
- Your original game files and single-player saves stay untouched, and your co-op worlds remain in `%LOCALAPPDATA%\LightUpTheTown\Saved\SaveGames\Coop\`.

<a id="hosting-sandbox-saves"></a>

<p align="center">
  <img src="docs/media/hdr_hosting_sandbox.svg" alt="Hosting, Sandbox and Saves" width="100%">
</p>

Click **Multiplayer** on the Title Screen to host or join, or open **Pause -> Co-op** while playing. Nametags tuck away automatically whenever pause or modal menus are open.

| Connection Mode | How It Works | Good For |
| --- | --- | --- |
| **Steam P2P (Valve SDR)** | Uses the game's existing Steamworks v157 runtime for relay connections, NAT traversal, **Friends-Only / Private / Public** rooms, **Steam Friends & Overlay Invites**, Rich Presence, and shareable **6-character Room Codes** (like `936QKJ`). | Playing online with friends without touching router settings. |
| **Encrypted LAN & Direct-IP UDP** | Custom reliable UDP transport encrypted with **`X25519`** + **`ChaCha20-Poly1305`** on port **`27777`** (configurable), with **`UDP 27778`** local LAN discovery. | Home LAN sessions, Steam Deck-to-PC play, or direct IP joins without Steam lobbies. |

### Pause Menu Co-op Hub

- **`SESSION`:** View or copy the 6-character Room Code or LAN address, open the Steam Invite Overlay, check connection status, or leave the session.
- **`SETTINGS`:** Adjust **Max Players (`2-8`, default `4`)**, **Travel Mode (`Free Roam` / `Follow Host`)**, **Cutscene Skip Mode (`Unanimous` / `Majority` / `Host Only` / `Anyone`)**, **Head-Bounce (`On`/`Off`)**, **Nametags (`On`/`Off`, local)**, **Starlight Flight (`OFF` / `GOLD` / `SILVER` / `RGB` / `PLAIN`, local)**, and **Allow Drop-In (`On`/`Off`)**.
- **`PLAYERS`:** Check which neighborhood each friend is decorating, **Warp to Player** in one click, and grant or revoke moderator access (**`MOD: OFF` / `MOD: ON`**).
- **`SANDBOX`:** Visible to the Host (and friends with **`MOD: ON`**) for coins, zone cheer, group summon, unlocks, Free Shopping, Unlimited Lights, Walk Speed, and synced Time of Day (`AUTO` / `DAY` / `EVENING` / `NIGHT` / `SNOWY`, including `TutHome` Night). Live sandbox rules and Time of Day return to defaults when leaving co-op.

<details>
<summary><strong>Full Sandbox table and menu screenshots</strong></summary>

| Category | Controls | Effect Across the Room |
| --- | --- | --- |
| **Wallet & Zone Cheer** | `+100 Coins`, `+1,000 Coins`, `Fill Zone Cheer (100%)` | Adds coins to the shared co-op wallet or fills the current neighborhood's `CheerMeter`. |
| **Group Teleport** | `Summon All Players` | Brings every connected player straight to your current neighborhood and position. |
| **Catalog Unlocks** | `Unlock All 66 Decorations`, `Unlock All 36 Outfits`, `Unlock All Towns` | Unlocks every decoration style (including `v1.2.1` Gold Tinsel and seasonal `ValentinesLunar` items), all 36 wearable outfits, or all 21 town areas for the party and refreshes palettes in place. |
| **Sandbox Rules** | `Free Shopping`, `Unlimited Lights`, `Walk Speed` (`1.0x` / `1.5x` / `2.0x`) | Synced room rules for free shop items, extended throw range and unlimited placement, and party walk speed. |
| **Starlight Flight (Personal)** | `Flight: OFF / GOLD / SILVER / RGB / PLAIN` | Saved locally in `config.toml` so each player chooses independently. Double-tap `Space` or press `F` on KB+M (`Shift` boost, `Space` up, `Ctrl`/`C` down), or double-tap `A` on controller (`L3` boost, `A` up, `B`/`R3` down). |
| **Time of Day** | `AUTO`, `DAY`, `EVENING`, `NIGHT`, `SNOWY` | Swaps native sky and lighting sublevels (including `TutHome` Night) without losing placed decorations, follows neighborhood travel, and applies for late-joiners. |

<table>
  <tr>
    <td align="center" width="50%">
      <sub><em>Title Screen with integrated Multiplayer button</em></sub>
      <p><a href="docs/media/screen_main_menu_coop.png"><img src="docs/media/screen_main_menu_coop.png" alt="Title Screen with Multiplayer button" width="100%"></a></p>
    </td>
    <td align="center" width="50%">
      <sub><em>Night-Sky Steam Co-op Lobby &amp; Room Code</em></sub>
      <p><a href="docs/media/screen_coop_lobby.png" alt="Night-Sky Steam Co-op Lobby" width="100%"></a></p>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <sub><em>Pause Co-op settings &amp; Warp to Player</em></sub>
      <p><a href="docs/media/screen_pause_coop.png"><img src="docs/media/screen_pause_coop.png" alt="Pause Co-op Settings Menu" width="100%"></a></p>
    </td>
    <td align="center" width="50%">
      <sub><em>Pause Sandbox &amp; Time of Day controls</em></sub>
      <p><a href="docs/media/screen_pause_sandbox.png"><img src="docs/media/screen_pause_sandbox.png" alt="Pause Sandbox tab" width="100%"></a></p>
    </td>
  </tr>
</table>

</details>

### Co-op Save Isolation

Single-player saves stay separate while a co-op session is active. Leaving co-op turns off save redirection so single-player loads your normal saves right where you left them, and Steam Host Migration promotes a guest's `_guest_cache\` into a full campaign folder if the Host disconnects.

| Folder / File | What Lives There | Modified by Co-op? |
| --- | --- | --- |
| `%LOCALAPPDATA%\LightUpTheTown\Saved\SaveGames\` | Your regular single-player saves | No (read-only during co-op) |
| `%LOCALAPPDATA%\LightUpTheTown\Saved\SaveGames\Coop\<CampaignName>\` | Hosted co-op campaign worlds | Host saves only |
| `%LOCALAPPDATA%\LightUpTheTown\Saved\SaveGames\Coop\_guest_cache\` | Guest join cache (with your local `UserOptions` grafted in) | Guest sessions (promoted on Host Migration) |
| `%LOCALAPPDATA%\LightUpTheTown\Saved\CoopMod\qol.toml` | Community Patch display, audio, decorating, and fix settings (auto-copied from `CommunityPatch\qol.toml` if present) | Local only |
| `%LOCALAPPDATA%\LightUpTheTown\Saved\CoopMod\controls.toml` | Personal keybinds, glyph pack, Look Invert, and accessibility options | Local only |
| `%LOCALAPPDATA%\LightUpTheTown\Saved\CoopMod\config.toml` | Co-op preferences, Flight trail choice, and LAN ports | Local only |
| `%LOCALAPPDATA%\LightUpTheTown\Saved\CoopMod\Backups\` | Verified rolling ZIP backups and installer solo save backups | Backup archive |

<a id="controls-display-sync"></a>

<p align="center">
  <img src="docs/media/hdr_controls_display.svg" alt="Controls, Displays and Sync" width="100%">
</p>

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>Night-Sky Controls Remapper</h3>
      <p>Open <strong>Pause &rarr; Controls</strong> or <strong>Options &rarr; Controls</strong> to tune bindings and comfort options.</p>
      <ul>
        <li>Rebind all 134 Enhanced Input actions across 4 Input Mapping Contexts with conflict detection and one-click swaps (hold <code>Esc</code> or Menu for <code>0.6s</code> to cancel).</li>
        <li>Click straight on 104-key ANSI KB+M (including Numpad), Xbox Series, PS5 DualSense, or Switch Pro diagrams.</li>
        <li>Choose prompt icons (<code>Auto</code>, <code>KB+M</code>, <code>Xbox</code>, <code>PlayStation</code>, <code>Nintendo</code>) and toggle Nintendo A/B confirm swap.</li>
        <li>Independent 4-way Look Invert (Mouse X/Y, Controller X/Y), 2.5D stick invert, Sprint/Aim/Tips toggles, Cutscene Skip mode (Hold or Single-Press), and Scissor Hold timing (<code>0.15s</code> to <code>1.00s</code>).</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <h3>What's Synced in Co-op</h3>
      <p>Synchronization runs inside <code>winhttp.dll</code> with weak-pointer guards so remote players leave your camera, physics, and UI alone.</p>
      <ul>
        <li>2 to 8 players at 30 to 240 Hz interpolation, all 10 <code>AnimBP_Holiday</code> montages, Starlight Flight tilt and trails, and DPI-scaled nametags.</li>
        <li>Multiplayer UE5 Verlet cable physics, all 66 held items and off-hand glowing bulbs, dynamic snow illumination, bikes, bounce pads, and Head-Bounce.</li>
        <li>All 66 <code>DS_*</code> decorations (including <code>v1.2.1</code> Gold Tinsel and <code>ValentinesLunar</code>), cross-player Undo safety, 36 outfits, shared coin ledger, 5 shops, <code>CheerMeter</code>, 21 areas, and Vote-to-Skip cutscenes.</li>
      </ul>
    </td>
  </tr>
</table>

<details>
<summary><strong>Full 8-row sync table and remapper screenshots</strong></summary>

| System | Details |
| --- | --- |
| **Remote Players & Animations** | Up to 8 players with smooth movement interpolation (30 to 240 Hz), all 10 `AnimBP_Holiday` animation montages (including throws), personal Starlight Flight tilt and soft `Gold`, `Silver`, or `RGB` sparkle trails, and DPI-scaled colored nametags that hide behind pause and modal screens. |
| **Multiplayer Cable Physics** | Synced UE5 Verlet cable physics for all 2 to 8 players: see friends throw light strands, carry live sagging tethers, snap second-throw whips, and watch cables swing and settle after landing. |
| **All 36 Outfits & Custom Colors** | Full sync of all 36 outfits across Body, Neck, and Head slots with custom RGB color palettes and held-item re-attachment after changing coats. |
| **Held Items, Bikes & Bounce Pads** | All 66 held items render on remote players with matching hand scale, material overrides, off-hand bulb previews, and dynamic snow-illuminating `PointLight` glow, plus rideable `BP_Bike2` bikes, shared Bounce Pads, and toggleable Head-Bounce. |
| **All 66 Decorations + Safe Undo** | Every `DS_*` decoration (22 cables/string lights/neon ropes/tinsel/Gold Tinsel/garland, 8 ornaments, and 36 props including `ValentinesLunar` items) syncs with exact scale, variant, throw arcs, and attachment hierarchy. Cross-player Undo protection keeps another player's Undo from removing your work. |
| **Shared Economy, 5 Shops & CheerMeter** | Conflict-free shared coin ledger, Host-synced unlocks across all 5 shops (*Antiques*, *Bakery*, *Bellflower Hardware*, *Clothing*, *Flowers*) with live palette refresh and unlock notices, Host-synced `CheerMeter` progress, Pause Sandbox controls, and synced Time of Day. |
| **21-Area Split-Map Exploration** | Explore all 21 locations independently in `Free Roam` or move together in `Follow Host`, warp to friends or summon the group, receive compressed zone snapshots on arrival or reconnect, plus synced `TutHome` / Chuck / Garage progression and spatial NPC dialogue relay. |
| **Story Cutscenes & Vote-to-Skip** | Synced story sequences and Bink movies with a Night-Sky Vote-to-Skip pill supporting `Unanimous`, `Majority`, `Host Only`, and `Anyone` modes, mid-cutscene skip support, and disconnect-safe vote updates. |

<table>
  <tr>
    <td align="center" width="50%">
      <sub><em>104-Key ANSI Keyboard + Numpad &amp; Mouse remapper</em></sub>
      <p><a href="docs/media/screen_remapper_kbm.png"><img src="docs/media/screen_remapper_kbm.png" alt="104-key Keyboard and Mouse Constellation Remapper" width="100%"></a></p>
    </td>
    <td align="center" width="50%">
      <sub><em>Xbox, PS5 DualSense &amp; Switch Pro diagrams and Look Invert</em></sub>
      <p><a href="docs/media/screen_remapper_controllers.png"><img src="docs/media/screen_remapper_controllers.png" alt="Xbox, PS5 DualSense, and Switch Pro controller diagrams" width="100%"></a></p>
    </td>
  </tr>
</table>

<p align="center">
  <sub><em>All synchronized decoration styles glowing together on Bellflower Elementary School at night</em></sub>
  <br>
  <a href="docs/media/screen_all_65_decorations.png"><img src="docs/media/screen_all_65_decorations.png" alt="Synchronized holiday decoration styles glowing on Bellflower Elementary School at night" width="840"></a>
</p>

</details>

### HiDPI & Aspect Ratio Support

| Aspect Ratio | Example Resolutions | Layout Notes |
| --- | --- | --- |
| 16:9 | 1280x720, 1920x1080, 2560x1440, 3840x2160 | Native scaling with crisp fonts, uniform 11-button Pause menu, and sharp diagrams. |
| 16:10 | 1280x800 (Steam Deck), 1920x1200, 2560x1600 | Extra vertical margin so bottom buttons and badges stay clear. |
| 21:9 | 2560x1080, 3440x1440 | Centered workspace plus Auto (&gt;1.85) or Always Vert+ under **DISPLAY & PERF** to keep vertical FOV intact. |

> [!TIP]
> **Rolling Backups & Config Migration:** Rolling backups wait for saves to finish writing and verify the `GVAS` header, trailer, and decodeability before keeping the ZIP (default 10 archives, configurable from 1 to 15 in **DECO & SAVES**). Existing settings in `Saved\CommunityPatch\qol.toml` copy into `Saved\CoopMod\qol.toml` automatically when no co-op file exists yet.

<a id="faq"></a>

<p align="center">
  <img src="docs/media/hdr_faq.svg" alt="FAQ and Troubleshooting" width="100%">
</p>

<details>
<summary><strong>Which game version is supported?</strong></summary>

*Light Up The Town* `v1.2.1` (Steam AppID `3419910`, BuildID `27616768`, UE `5.4.4-35576357`), plus `v1.2.0` (BuildID `27239059`, identical engine binary). The stock Windows executable SHA-256 hash is `961dc5b66f0c727fc080dc4c24acbe4e25ea232e184aa45d4fd08f9e70a1029c`. If a future game update changes the hash, `LUTT-Coop-Setup.exe` warns you before installing (pass `--force` only if you want to skip the hash warning).

</details>

<details>
<summary><strong>How can I verify my download?</strong></summary>

Compare your download against `SHA256SUMS.txt` from the release page:

```powershell
Get-FileHash LUTT-Coop-Setup.exe, LUTT-Coop-v1.2.0.zip -Algorithm SHA256
```

You can also verify the GitHub Actions build provenance attestation with the GitHub CLI:

```powershell
gh attestation verify .\LUTT-Coop-Setup.exe --repo the-pravus/Light-Up-The-Town-Coop
gh attestation verify .\LUTT-Coop-v1.2.0.zip --repo the-pravus/Light-Up-The-Town-Coop
```

</details>

<details>
<summary><strong>Why did Windows Defender or SmartScreen show a warning?</strong></summary>

`LUTT-Coop-Setup.exe` and `winhttp.dll` are unsigned indie builds compiled on GitHub Actions' public Windows runners, and `winhttp.dll` proxies into Unreal Engine in memory (the same technique used by UE4SS and ReShade). Antivirus heuristics often flag brand-new unsigned DLL proxies until a release builds download history.

- Use `LUTT-Coop-v1.2.0.zip` if the installer triggers SmartScreen (it contains only `winhttp.dll` and `README.txt`).
- Inspect the public [**Actions**](https://github.com/the-pravus/Light-Up-The-Town-Coop/actions/workflows/build.yml) logs and build provenance attestations.
- Compare against `SHA256SUMS.txt` or compile locally from source below.

</details>

<details>
<summary><strong>Do I need to forward ports, or can I change the LAN port?</strong></summary>

- **Steam P2P:** No port forwarding needed; Steam relays traffic through Valve SDR.
- **LAN & Direct-IP:** Allow **UDP `27777`** (gameplay) and **UDP `27778`** (local discovery) in Windows Firewall when hosting over LAN or Direct-IP.
- **Custom LAN port:** Open **Multiplayer -> Host** and enter any port (`1` to `65535`) in **`LAN PORT (UDP)`** before creating a lobby (saves to `Saved\CoopMod\config.toml`), or edit `lan_port` and `lan_beacon_port` directly in `config.toml` and restart. Friends joining by Direct IP type `ip:port` or pick the room from the LAN list.

</details>

<details>
<summary><strong>Will legacy mod loaders conflict?</strong></summary>

If you have legacy UE4SS loader files installed, check the cleanup option in `LUTT-Coop-Setup.exe` (or pass `--disable-legacy`) to move them safely into `<game_dir>\_disabled_mods\` without deleting anything.

</details>

<details>
<summary><strong>Where are the logs if I run into a bug?</strong></summary>

Logs live at `%LOCALAPPDATA%\LightUpTheTown\Saved\CoopMod\lutt_coop.log`. Attach it to a GitHub issue along with your GPU, resolution, and whether you were hosting or joining over Steam or LAN.

</details>

<details>
<summary><strong>Can I still play solo with the mod installed?</strong></summary>

Yes. Single-player runs normally with the five-tab Community Patch settings window, decorating tools, Controls Remapper, Look Invert, and accessibility options while keeping your solo saves separate from co-op worlds.

</details>

<details>
<summary><strong>Upgrading from v1.1.0 (protocol v3)</strong></summary>

`v1.2.0` upgrades the wire protocol from `v2` to **`v3`** to support `v1.2.1` Gold Tinsel (66 decorations), expanded Time of Day (`TutHome` Night), and shared QoL updates. Everyone in your lobby needs to update to `v1.2.0`. Existing hosted worlds in `SaveGames\Coop\`, `controls.toml`, and `config.toml` stay intact across upgrades.

</details>

<a id="building-from-source"></a>

<details>
<summary><strong>Building from Source (9 Rust Crates)</strong></summary>

LUTT-Coop is written in pure **Rust** targeting Win64 MSVC with no Unreal Engine SDK needed. Engine offsets, AOB patterns, and UE `5.4.4` struct layouts live in [`docs/VERIFIED_OFFSETS.md`](docs/VERIFIED_OFFSETS.md).

Prerequisites on Windows: **Windows 10/11 (x64)**, **Rust** (`stable-x86_64-pc-windows-msvc` + MSVC Build Tools), **PowerShell**, and **Python `3.10+`** (stdlib only for PE export checks).

| Crate | Purpose |
| --- | --- |
| [`crates/lutt-protocol`](crates/lutt-protocol) | Wire protocol (`v3`), Coin CRDT ledger, decoration dependency graph, Sandbox actions, cutscene vote state machine, input conflict solver, and TOML configs |
| [`crates/lutt-gvas`](crates/lutt-gvas) | Pure-Rust UE `5.4.4` GVAS `.sav` codec and local `UserOptions` slicer/grafter |
| [`crates/lutt-transport`](crates/lutt-transport) | Steamworks v157 P2P SDR bridge and `X25519`/`ChaCha20-Poly1305` encrypted LAN/Direct-IP UDP transport and discovery beacon |
| [`crates/lutt-ue5`](crates/lutt-ue5) | UE `5.4.4` Shipping AOB scanner, ABI structs, reflection helpers, `FNamePool` / `GUObjectArray` / `ProcessEvent` bindings, and hook wrappers |
| [`crates/lutt-assets`](crates/lutt-assets) | Embedded Night-Sky UI art, 4 controller/keyboard diagrams, and 137 platform prompt glyphs |
| [`crates/lutt-qol-schema`](crates/lutt-qol-schema) | Pure-Rust configuration, input conflict, save profile, and blueprint JSON/TOML schemas |
| [`crates/lutt-qol`](crates/lutt-qol) | Shared QoL, bugfix, graphics, camera, audio, decorating, UI, and input runtime |
| [`crates/lutt-coop-dll`](crates/lutt-coop-dll) | Single-DLL `winhttp.dll` proxy (matching all 70 System32 exports and ordinals), Night-Sky Co-op & Sandbox UI, save isolation, and gameplay sync |
| [`crates/lutt-installer`](crates/lutt-installer) | Standalone Win32 GUI and CLI installer (`LUTT-Coop-Setup.exe`) with embedded `winhttp.dll` |

```powershell
# 1. Run the workspace release test suite (warnings denied)
$env:RUSTFLAGS = "-D warnings"
cargo test --workspace --release --all-targets

# 2. Build winhttp.dll, verify PE exports/imports, embed into Setup.exe, and write dist/
powershell -ExecutionPolicy Bypass -File scripts/package_release.ps1

# 3. Run the standalone PE export/import check directly
python scripts/audit_pe.py --edition coop --dll target/release/winhttp.dll

# 4. (Optional) Copy your local build to your Steam install
powershell -ExecutionPolicy Bypass -File scripts/deploy_dev.ps1
```

`scripts/package_release.ps1` outputs `dist/LUTT-Coop-Setup.exe`, `dist/LUTT-Coop-v1.2.0.zip`, and `dist/SHA256SUMS.txt`.

</details>

<a id="credits"></a>
<a id="license"></a>

<p align="center">
  <img src="docs/media/hdr_credits.svg" alt="Credits and License" width="100%">
</p>

LUTT-Coop is an unofficial, fan-made community mod and is not affiliated with or endorsed by **Meadow Studios**. Huge thanks to **Meadow Studios** for creating *Light Up The Town*. Please support the game on Steam!

> [!NOTE]
> ### Community Shout-Out: BadSignal Software
>
> A huge thank you to [**ShadowCanvas815**](https://github.com/ShadowCanvas814) and [**Ctr1_sOftw4re**](https://github.com/Ctr1s0ftw4re) ([**BadSignal Software**](https://github.com/BadSignal-Software)) for all the heart and work they put into *Light Up The Town* modding! Their [**Lutt-Net**](https://github.com/BadSignal-Software/Light-Up-The-Town-Multiplayer-Mod) project sparked the idea to add flying here and helped highlight several polish details along the way (held light sizing, off-hand bulbs, mid-air throws, and the main menu fade-out). Be sure to check out their work and keep an eye out for their upcoming mods:
>
> [![BadSignal Software](https://img.shields.io/badge/GitHub-BadSignal%20Software-181717?style=flat-square&logo=github)](https://github.com/BadSignal-Software)
> [![Lutt-Net](https://img.shields.io/badge/Project-Lutt--Net-6f42c1?style=flat-square&logo=github)](https://github.com/BadSignal-Software/Light-Up-The-Town-Multiplayer-Mod)
> [![Mod Manager](https://img.shields.io/badge/Tool-Mod%20Manager-2ea44f?style=flat-square&logo=github)](https://github.com/BadSignal-Software/Light-Up-The-Town-Mod-Manager)
> [![Save Manager](https://img.shields.io/badge/Tool-Save%20Manager-0969da?style=flat-square&logo=github)](https://github.com/BadSignal-Software/Light-Up-The-Town-Save-Manager)

**Source-Available License:** Public for reading, security inspection, and personal local builds, while redistribution, re-uploads, and modified forks require permission. See [LICENSE](LICENSE) for the full terms.

<p align="center">
  <img src="docs/media/footer_village.png" alt="Snowy Bellflower barn, windmill, and twinkling lights at twilight" width="100%">
</p>
