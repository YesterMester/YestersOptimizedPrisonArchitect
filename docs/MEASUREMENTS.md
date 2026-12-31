# Measurements and checks

Everything here ran on a Steam Deck (4 cores, 8 threads, 16 GB) in desktop mode with Proton 11, at 1920×1080, with the Steam build `The_Jailhouse_1.02`. Single runs of the same thing differ by 10–20 %. Tests run in a separate copy of the game with copies of the saves.

## Vanilla and YOPA v3.4

Both sides of the [video](https://github.com/YesterMester/YestersOptimizedPrisonArchitect/releases/latest/download/comparison.mp4) come from these runs. "Vanilla" is the plain Steam game without any patch. Both versions start from the same copy of a save, get the same clicks and draw without vertical sync, so the frame rate is not capped. Both were filmed while they ran, which costs both a little speed.

| Test | Vanilla | YOPA |
| --- | ---: | ---: |
| Main menu | 26.0 FPS | 375 FPS |
| Forever Inn, close up | 21.4 FPS | 60.5 FPS |
| Forever Inn, fastest speed | 16.6 FPS | 35.7 FPS |
| Forever Inn, whole prison in view | 14.9 FPS | 35.5 FPS |
| Workshop prison, 4,910 people | 0.16 FPS | 14.3 FPS |

Every number is the median over a clip of 6 to 13 seconds. For the whole prison, the full screen was filmed and not only half of it, which cost both versions more speed. The only exception is vanilla in the Workshop prison: three pictures in the whole clip are too few for a median, so that number is pictures per time. The Workshop prison was filmed 110 seconds after loading with YOPA. Vanilla got 270 seconds, because its second picture took 84 seconds to appear, and it did not get faster than 0.44 FPS in five and a half minutes. Without filming, YOPA reached a median of 15.5 FPS there, with the clock at 96 % of normal speed. The game used up to 4.6 GB of memory with YOPA and 7.5 GB without it.

"Forever Inn" is the premade prison with the most people and objects of all that come with the game (478 prisoners, 94 guards). It ran without mods. The large prison is *This prison took me six years to* from the Workshop with 4,910 people, about 38,000 objects and 37 active mods.

The main menu is not a like-for-like comparison: vanilla runs a random premade prison behind the menu, and YOPA skips that. The numbers change a lot from start to start: other runs gave 67 FPS for vanilla, and 191 and 460 FPS for YOPA.

### Even movement

v3.4 counts every frame in which people moved clearly more or less than the time that had passed. In a prison with 604 people, the speed was changed ten times within a minute, also quickly between the slowest and the fastest: 31 of 3,921 frames were uneven (0.8 %) and 14 came late (0.4 %).

### Fog of war

The game goes over the whole map 1.75 times per second and makes every tile that nobody sees a little darker. Read from the running game in Forever Inn, 20 seconds after loading:

| | Passes over the map per second |
| --- | ---: |
| Vanilla | 1.75 |
| v3.3 | 0.36 |
| v3.4 | 1.75 |

In the 4,910-person prison, the right speed makes a step 8 % longer (235 instead of 217 ms). In v3.3 a step covered several frames, but the fog only counted one of them, so areas stayed visible for too long. Light, weather, the riot level and two timers use the same clock and were fixed with it.

### Correctness checks

`sim_verify=1` runs the original searches beside the new ones. One minute in the large prison:

| Checked | Results compared | Differences |
| --- | ---: | ---: |
| Places for needs | 23,752,260 | 0 |
| Objects on screen | 12,998,128 | 0 |
| Tile descriptions | 1,225,148 | 0 |
| Vertex ranges drawn | 191,940 | 0 |
| Jobs | 13,312 | 0 |
| Zombie searches | 5,850 | 0 |
| Staff posts | 2,808 | 0 |
| Shown places put back after drawing | 2,105 | 0 |
| Simulation steps dropped | | 0 |

## v3.3, multi-core simulation

The test prison is *This prison took me six years to* from the Workshop: 400×320 cells, 4,910 people, about 38,000 objects and 37 active mods. One run of about 100 seconds per row, evaluated from 25 seconds after loading. Repeated runs differ by up to 10–20 %.

| Version | Settings | Clock (100 % = normal speed) | Median FPS | CPU time of a step |
| --- | --- | ---: | ---: | ---: |
| v3.2 with counters | default | 9 % | 1.5 | 550–1,280 ms |
| v3.3 build 28 | `step_max_ms=300` | 91 % | 14.7 | 208 ms |
| v3.3 build 29 | `step_max_ms=300`, VBO on | 91 % | 15.0 | 214 ms |
| v3.3 build 31 | `step_max_ms=400` | 97 % | 14.7 | 220 ms |
| v3.3 release build, 240 s | default | 99 % | 15.0 | 199 ms |
| v3.3 release build, 200 s | the game's own walking and search rules, `step_max_ms=200` | 61 % | 13.1 | 232 ms |

The whole game used 263 % of the 800 % that eight logical CPUs offer. The main thread was at 90 % and the seven next busiest threads were at 23–25 % each or below. The step itself still runs on the main thread, so more cores do not make it proportionally faster.

### Correctness checks

`sim_verify=1` runs the original search next to the new one and compares the results. Build 32, one run without and one with the game's VBO option:

| Checked | Without VBO | With VBO | Differences |
| --- | ---: | ---: | ---: |
| Places for needs | 23,827,664 | 36,683,705 | 0 |
| Objects on screen | 16,382,256 | 16,574,536 | 0 |
| Tile descriptions | 2,919,381 | 3,019,149 | 0 |
| Zombie searches | 11,948 | 12,367 | 0 |
| Staff posts | 5,222 | 5,375 | 0 |
| Jobs | 25,737 | 26,881 | 0 |
| Vertex ranges drawn | not used | 222,727 | 0 |

Builds 29 and 30 had failed the last check (473 and 322 differences, all in the main menu or right after loading): a ground mesh could be drawn a second time with another visible part, or both meshes could wait at once. Build 32 keeps the state per mesh and sends missing rows before drawing.

### Do people still walk as much?

Distance walked by everybody per game second, at the same time of the game's night. The control run used `idle_search_seconds=0`, `reform_rescan_minutes=0`, `step_max_ms=200` and `walk_step_ms=0`.

| Game time | v3.3 | Control |
| --- | ---: | ---: |
| 00:36 | 72 tiles | 113 tiles |
| 00:42 | 97 | 158 |
| 00:48 | 143 | 150 |
| 01:00 | 135 | 131 |
| 01:18 | 117 | 115 |

Only the first 10–15 game minutes after loading differ. The slow decline afterwards is the same in both.

### Saving, loading and settings

Build 33, one run each:

- Loading another prison from the running one: no crash, 14.7 FPS and 209 ms per step afterwards.
- Saving from the running prison: the file has 527,644 balanced sections and the same number of prisoners, staff and beds as the original. It loads and runs.
- `multicore_simulation=0`: all new parts report `[SKIP]`, and single steps took up to 6.7 seconds again.

### Known limits

- The first time a script asks for nearby objects, about 1,700 script handles are built in one call. That blocked the picture for 0.7–0.8 seconds, three times in the long run, the last time 98 seconds after the game window opened. The remaining 144 seconds had none.
- Handles are rebuilt every 8 game hours, at a different moment for each object.
- Deliberate changes: idle staff look for a post every 30 game seconds, and a reform programme that found nobody searches again after about 5 game minutes. One step may cover up to 0.4 seconds; walking is still calculated in pieces of 0.1 seconds.
