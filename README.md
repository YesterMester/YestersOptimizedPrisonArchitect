# YestersOptimizedPrisonArchitect (YOPA)

**A performance patch that makes Prison Architect run fast and smooth, even in huge prisons. For Windows and Steam Deck / Linux.**

[![Vanilla and YOPA side by side](docs/media/comparison.webp)](https://github.com/YesterMester/YestersOptimizedPrisonArchitect/releases/latest/download/comparison.mp4)

*Ran on Steam Deck (desktop mode - Proton). Works on Windows too. Biggest premade prison, same save, same clicks, FPS not capped. Left: vanilla. Right: with YOPA. [Watch the full video](https://github.com/YesterMester/YestersOptimizedPrisonArchitect/releases/latest/download/comparison.mp4).*

### [⬇ Download the latest version](https://github.com/YesterMester/YestersOptimizedPrisonArchitect/releases/latest)

| Your system | File |
| --- | --- |
| Windows | `YestersOptimizedPrisonArchitect.exe` |
| Steam Deck / Linux | `YestersOptimizedPrisonArchitect` |

## Why the game gets so slow

Prison Architect does almost all of its work on one processor core. Every prisoner, guard, door and pipe waits in the same line, and the picture waits behind them. The bigger your prison, the longer that line. A faster graphics card does not help, and the other cores of your PC have almost nothing to do.

This patch goes to that line and makes it shorter. It spreads work over all your cores, removes work the game was doing again and again for nothing, and draws people smoothly while the simulation is still calculating.

## What you get

Ran on Steam Deck (desktop mode - Proton) at 1920×1080, FPS not capped. **YOPA works on Windows too**, just use the Windows file.

| | Vanilla | YOPA |
| --- | ---: | ---: |
| "Forever Inn", the premade prison with the most people, close up | 21 FPS | **61 FPS** |
| The same, at the highest game speed | 17 FPS | **36 FPS** |
| The same, whole prison in view | 15 FPS | **36 FPS** |
| Workshop prison with 4,910 people and 37 mods | 0.2 FPS | **14 FPS** |
| Main menu\* | 26 FPS | **375 FPS** |

\* Vanilla runs a random prison behind the menu, so the numbers change from start to start. YOPA skips that prison.

- **Large prisons run at normal speed again.** In vanilla, the clock of a very large prison almost stands still. With YOPA it ran at 96 % of its normal speed with 4,910 people.
- **People walk smoothly.** They no longer jump from place to place, and what they carry stays in their hands. This also holds when you change the game speed.
- **All your cores work.** The patch looks at your PC and decides by itself how many to use. There is nothing to set up.
- **Faster start.** The game appeared after about 12 seconds instead of 25, because its files no longer have to be unpacked at every start. You can skip the Paradox Launcher as well.
- **No freeze after a long pause** when you play with script mods.
- **No creeping slowdown on Steam Deck and Linux.** The longer you played there, the slower the game became. That is fixed.
- **Your saves stay normal saves.** You can remove the patch at any time and keep playing them.

## Why this one is different

Most tips for a faster Prison Architect tell you to build smaller, turn off graphics options or remove mods. This patch works on the game engine itself, so you can keep your prison the way it is.

- **A multi-core simulation.** I know of no other patch that gives this game one.
- **It goes after what is really slow.** More than 30 slow places in the engine were found by measuring the running game, not by guessing.
- **The simulation is checked, not just faster.** A built-in test runs the original searches beside the new ones and counts every difference. In a prison with 4,910 people it compared millions of results and found none.
- **It stays out of your way.** One small file does the work. No program runs in the background, and the game's own program file is not changed.
- **Everything is open.** You can read the [source](dll/src), the [technical details](docs/TECHNICAL.md) and the [measurements](docs/MEASUREMENTS.md), including the ones that are not perfect.

For large prisons, I think this is the best performance fix Prison Architect has ever had. Try it on your biggest prison and see for yourself.

## Install

You need the Steam version of Prison Architect with the last official update ("Sunset", `The_Jailhouse_1.02`). Close the game first.

### Windows

1. Download `YestersOptimizedPrisonArchitect.exe` from the [latest release](https://github.com/YesterMester/YestersOptimizedPrisonArchitect/releases/latest) and start it.
2. Windows may say that it does not know this program, because it is new and has no paid certificate. Click **More info**, then **Run anyway**. See [Is it safe?](#is-it-safe) for how to check the file first.
3. The game folder is found by itself. If not, choose the folder that contains `Prison Architect64.exe`.
4. Click **Install**, then start the game from Steam as always.

### Steam Deck and Linux

1. Switch to desktop mode and download `YestersOptimizedPrisonArchitect` from the [latest release](https://github.com/YesterMester/YestersOptimizedPrisonArchitect/releases/latest).
2. Right-click the file, open **Properties → Permissions**, allow it to run as a program, then start it.
3. Click **Install**.
4. In Steam, right-click Prison Architect, open **Properties → General → Launch Options** and paste this line. Without it, the patch is not loaded:

   ```
   WINEDLLOVERRIDES="glu32=n,b" %command%
   ```

**The first start takes about 15 seconds longer.** The game files are unpacked once and kept, which needs about 440 MB of disk space. Every start after that is faster.

### Uninstall

Start the same program again and click **Uninstall**. It puts back every file it replaced. Do this before you uninstall the game or if you want to compare.

## Recommended together

This patch makes the game fast. It does not fix the game's other bugs, but these do, and they work together with it:

| Mod | What it does | Good to know |
| --- | --- | --- |
| [Tyr's Community Patch](https://github.com/Tyr077/tyrs-prison-architect-community-patch) | Fixes bugs in the game program itself | Install it before or after this patch, the order does not matter |
| [Ozone's Fixes & QoL All-In-One](https://steamcommunity.com/sharedfiles/filedetails/?id=2978340955) | A large collection of bug fixes and small improvements | Put it below all other mods in the mod list |
| [Ozone's Fixes & QoL Extras Add-on](https://steamcommunity.com/sharedfiles/filedetails/?id=3147736039) | More changes, optional | Needs the All-In-One and goes above it. Read its Workshop page first: without Tyr's patch it needs one more small mod so that pop-up alerts keep working |

I made none of these three. All credit goes to their authors.

## Limits right now

- **The main part of the simulation still runs on one core.** The other cores prepare its work, find paths and help with drawing. This is why a very large prison is much faster than before, but not at 60 FPS.
- **How much you gain depends on your prison.** Small prisons already ran well. The larger and busier yours is, the more you will notice.
- **Large prisons with many mods need memory.** The one with 4,910 people and 37 mods uses about 4.6 GB (vanilla: 7.5 GB).
- **The highest game speeds need a lot of power.** In very large prisons they cannot reach their full speed.
- **Short hitches of up to a second** can happen in the first one or two minutes after loading a large prison with many script mods.
- **People are shown a moment behind the simulation.** Usually this is 0.1 to 0.3 seconds, in very large prisons up to about one second. That is what makes them move smoothly.
- **Two small changes in behaviour:** idle staff look for a new post every 30 game seconds, and a reform programme that found no prisoner waits 5 game minutes before it looks again. Both can be set back in `yester_perf.ini`.
- **All tests ran on Steam Deck (desktop mode - Proton).** YOPA is built for Windows as well, and the Windows installer was tested through Proton, but I have no results from different Windows PCs yet. If something is wrong on yours, [please tell me](https://github.com/YesterMester/YestersOptimizedPrisonArchitect/issues).
- **Only the last Steam version of the game** is supported. With any other version, the parts that do not fit stay off.

## Is it safe?

- **It never goes online** and collects nothing.
- **It needs no administrator rights.** It only writes into the game folder, and on Linux also into the graphics driver's settings file `~/.drirc`.
- **It does not change the game's program file.** The patch is one file, `glu32.dll`, that the game loads when it starts. It checks every place in memory before it changes anything and leaves out what does not match.
- **It keeps the originals** of all files it replaces and puts them back when you uninstall. That is mainly the starter of the Paradox Launcher, and only if you let YOPA skip it.
- **No release is built by hand.** GitHub builds every download from the source on this page, checks installing and uninstalling, scans the files with ClamAV and publishes them. The [build logs](https://github.com/YesterMester/YestersOptimizedPrisonArchitect/actions) are public.

You can check your download yourself. Every release lists the SHA-256 sums, and with the [GitHub CLI](https://cli.github.com) this command proves that the file was built here:

```
gh attestation verify YestersOptimizedPrisonArchitect.exe --repo YesterMester/YestersOptimizedPrisonArchitect
```

ClamAV finds nothing in the files. Some other virus scanners may still warn you, because a program that puts a DLL into a game folder looks suspicious to them, and new programs without a paid certificate often get such warnings. If you are not sure, upload the file to [VirusTotal](https://www.virustotal.com) or [build it yourself](#build-it-yourself).

## If something does not work

1. Look into `yester_perf.log` in the game folder. Every part of the patch says `[OK]` or `[SKIP]` there. If the file does not exist, the patch was not loaded: on Steam Deck and Linux, check the launch option.
2. After a game update or **Verify integrity of game files** in Steam, install the patch again.
3. Still stuck? [Open an issue](https://github.com/YesterMester/YestersOptimizedPrisonArchitect/issues) with your `yester_perf.log`, your processor and roughly how many prisoners you have.

To turn off a single part, open `yester_perf.ini` in the game folder. `multicore_simulation=0` turns off the multi-core simulation, `smooth_people=0` the smooth movement. All settings are explained in the [technical details](docs/TECHNICAL.md).

<details>
<summary><b>Command line</b></summary>

```
YestersOptimizedPrisonArchitect --status  [game folder]
YestersOptimizedPrisonArchitect --apply   [--preset recommended|heap-only] [--skip-launcher|--no-skip-launcher] [game folder]
YestersOptimizedPrisonArchitect --revert  [game folder]
```

`--status` and a game folder as argument work in the Linux version only. The Windows version uses the folder it finds by itself.

</details>

## Build it yourself

You need Linux, [rustup](https://rustup.rs) and Python 3. The right compiler version is installed by itself.

```
git clone https://github.com/YesterMester/YestersOptimizedPrisonArchitect
cd YestersOptimizedPrisonArchitect
./rebuild_all.sh
```

Both programs are then in the `release` folder.

## License

[MIT](LICENSE). This is a fan project. It has no connection to Paradox Interactive, Double Eleven or Introversion Software, and it contains no files from the game. Prison Architect belongs to its owners.
