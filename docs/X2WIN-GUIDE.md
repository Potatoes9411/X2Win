# X2Win: playing your own copy of GTA VI (Xbox Series version) on a PC

This guide takes you from nothing to the game in your Steam library. It takes
about 30-60 minutes the first time, mostly waiting for downloads and builds.

**You need your own copy of the game, taken from your own console.** This
project gives you the program that runs it. It contains no game files, and none
are shared or downloaded for you. It is not affiliated with or endorsed by
Rockstar Games or Take-Two. Do not ask anyone for game files.

---

## 1. What your PC needs

| | Minimum | Recommended |
|---|---|---|
| Windows | 10 or 11, 64-bit | 11, 64-bit |
| CPU | any with AVX2 (Intel 4th gen / AMD Ryzen or newer) | 8 cores or more |
| Graphics card | DirectX 12 with Shader Model 6.6 and mesh shaders: **NVIDIA RTX 20-series**, **AMD RX 6000-series** or newer | 12 GB of graphics memory or more |
| RAM | 32 GB | 64 GB |
| Disk | your game's size plus about 30 GB for the build and caches, on an SSD | NVMe SSD |

Your graphics driver should be up to date. Windows 10 needs the DirectX 12
Agility SDK for this; Windows 11 does not.

**How fast is it?** It is a work in progress. Expect anything from under 5 fps to
over 20 fps, depending on your PC and the scene. The CPU matters more than the
graphics card: a laptop with an RTX 5070 Ti and a Ryzen AI 9 365 renders about
10 fps in the opening (about 38 shown with frame generation). With 32 GB, close your
browser, Discord and other programs while you play: when memory runs out the
game drops to a few fps and the sound stutters.

---

## 2. Your copy of the game

Put your copy of the game in a folder of its own, for example
`D:\Games\GTA VI`. That folder must contain `game_scarlett_master.exe`,
`shaders.rpf` and the game's other files. Keep it **outside** the X2Win folder.

This guide does not cover how to copy a game off a console.

---

## 3. Download X2Win

1. Install Git if you do not have it: <https://git-scm.com/download/win> (the
   setup in step 4 can also install it for you).
2. Open **PowerShell** (Start menu, type `PowerShell`) and run:

```powershell
cd D:\
git clone https://github.com/X2Win-scarlett/X2Win
cd X2Win
```

You can pick any folder instead of `D:\`. Use a drive with plenty of space.

---

## 4. Run the setup

In the same PowerShell window:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\setup.ps1
```

The setup:

1. **Checks your PC.** If Git, Rust or the Microsoft C++ build tools are
   missing, it offers to install them (answer `Y`). The C++ build tools are a
   few GB. If it says to open a new window, close PowerShell, open it again,
   `cd` back to the X2Win folder and run the same command again.
2. **Asks for your game folder.** Choose the folder from step 2.
3. **Builds the program.** This takes 5-15 minutes the first time.
4. **Translates the game's shaders.** This takes a few minutes, once.
5. **Builds the launcher** (a Rust program) with the GTA VI icon, made from your
   own game files. It puts **X2Win Launcher** on your desktop, and both
   **X2Win Launcher** and **Grand Theft Auto VI** in the Start menu.

When it says **All set**, you are done.

---

## 5. Play

Open **X2Win Launcher** from the desktop and press **PLAY**.

- The first time in the game is slow and stutters for a while: your graphics
  driver builds its shaders. It gets better the more you play.
- If the screen stays black but you hear sound, wait: it is still building.
- Controller: plug in an Xbox controller before you start.
- Keyboard and mouse: turn on **Settings > Controls > Keyboard and mouse**.
  Press **F2** or **~** in game to lock the mouse for looking around.

### Settings

- **Automatic** (the default) picks the best settings for your graphics card and
  RAM. Most people should leave it on.
- **Custom** lets you change everything. Changing any setting switches to
  Custom, and every change is saved as soon as you make it:
  - console profile: Series X is sharper, Series S is faster and uses less memory;
  - output resolution, FSR upscaling to 4K, brightness;
  - ray-traced lighting, which is slower;
  - which graphics card to use;
  - the renderer patches, the pipeline wait and the number of pipeline workers;
  - safe mode, the performance overlay, and keyboard and mouse.
- **RESET TO RECOMMENDED** puts everything back.

### Two engines: one for NVIDIA, one for AMD

X2Win can play the game with two emulators, and picks one for your graphics card:

- **NVIDIA card:** [Darner](https://codefloe.com/TrustNo1/Darner) (the continuation
  of VIctory-NVIDIA), made for NVIDIA cards, with DLSS and frame generation. The
  setup asks to download and build it, into `engines\darner`.
- **AMD, Intel or other card:** X2Win's own, from Belobug's AMD version.

The launcher and **Play GTA VI** make the same choice. To pick one yourself,
use **Settings > Engine**. Both use the same saves, and the saves are copied to
`x2win-save-backups` in the save folder each time the engine changes.

With Darner, **Settings** shows its own options:

- **DLSS** sharpens the picture, but doesn't raise the frame rate on every PC.
- **Frame generation** adds in-between frames, so motion looks smoother, but
  the game doesn't respond any faster. It turns DLSS on.
- Both need NVIDIA's DLSS files: **GET NVIDIA FILES** downloads them once
  (about 70 MB, from NVIDIA's own GitHub).
- In the game, **F1** opens Darner's own menu. What you save there wins
  over the launcher's settings; **CLEAR F1 MENU SETTINGS** undoes that.
- Settings that only X2Win's own engine has, like graphics quality, FSR,
  and the renderer patches, are hidden. Keys: the launcher's **CONTROLS** page writes

### Add it to Steam

Press **ADD TO STEAM** in the launcher and choose:

- **This launcher**: Steam opens the menu first.
- **The game directly**: Steam starts the game right away with your saved
  settings, using `Play GTA VI.exe`.

Steam closes for a moment while the game is added, then starts again. The
library cover, banner, background and icon are made automatically from your own
game files: no account or API key is needed.

Optional: for community-made artwork instead, make a free key at
<https://www.steamgriddb.com/profile/preferences/api>, paste it into
**Settings > Steam artwork**, and turn on **Use SteamGridDB community art** when
you add the game.

### Pin it to the taskbar, Start or the desktop

Press **PIN & SHORTCUTS**, choose **Play GTA VI** (straight into the game) or
**X2Win Launcher** (the menu), then:

- **TASKBAR**: Windows 11 asks "Pin to taskbar?". Click **Yes**. This needs an
  up-to-date Windows 11. If Windows doesn't allow it on your PC, the launcher
  opens the Apps window: right-click the program and choose **Pin to taskbar**.
- **START MENU**: adds it to Start (All apps) and opens the Apps window.
  Windows doesn't let programs pin themselves to the top of Start, so
  right-click it there and choose **Pin to Start**.
- **DESKTOP**: puts a shortcut on your desktop.

---

## 6. Updating

Press **SETUP & UPDATE** in the launcher, or run `scripts\setup.ps1` again. It
pulls the newest version, rebuilds and translates shaders again.

---

## 7. When something goes wrong

| What you see | What to do |
|---|---|
| The setup stops with a build error | Make sure the Microsoft C++ build tools are installed. Run setup again in a new PowerShell window. |
| "No game_scarlett_master.exe" | Choose the folder that holds the game's files directly, not a folder above it. |
| Very low fps, stuttering sound | Close your browser, Discord and other programs. Use **Automatic**, or **Series S** in Custom. |
| Black screen with sound | Wait a minute: shaders are still being built. |
| The game closes or crashes | Press **OPEN LOGS** in the launcher and share the newest `.log` file when you ask for help. Try **Safe mode** in Custom. |
| It uses the wrong graphics card (laptops) | Settings > Performance > Graphics card: choose your NVIDIA or AMD card. |
| Faces do not move | Known on some cards; it is being worked on. |

---

## Credits

X2Win is a fork of [Belobug/VIctory-Belobug-AMD](https://github.com/Belobug/VIctory-Belobug-AMD),
which builds on [VIctory](https://github.com/Marvisak/VIctory) and many other
people's work (README.md, "Credits"). The NVIDIA speed fixes come from
the reports in that repository's issue #346. GPL-3.0-or-later.
