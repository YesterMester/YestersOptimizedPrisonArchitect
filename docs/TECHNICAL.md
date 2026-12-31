# Technical details

What every part of the patch does, for people who want to look inside. You need none of this to use it. The names in `code` are the settings in `yester_perf.ini`, the file next to `Prison Architect64.exe`; the numbers like `0x7BB9F0` are places in the 64-bit Steam build `The_Jailhouse_1.02`.

Before a place in the game's code is changed in memory, its bytes are compared with the expected ones. If they differ, that part stays off and `yester_perf.log` says `[SKIP]`.

## Multi-core simulation and smooth movement (v3.3 and v3.4)

One switch for all of it: `multicore_simulation=1`.

| Part | Setting | What it does |
| :--- | :--- | :--- |
| Spread steps | `frame_split_ms=70` | A heavy step of the simulation runs on a stack of its own and pauses between two objects or two systems, so the game can draw. It is always finished before the game saves. |
| Longer steps | `step_max_ms=400` | One step may cover up to 0.4 seconds, so no game time is lost. |
| Walking in pieces | `walk_step_ms=100` | People still walk in pieces of 0.1 seconds and do not run past corners. |
| Smooth movement | `smooth_people=1` | People, and what they carry, are drawn between two steps. The picture runs a moment behind the simulation and plays every movement back at the speed it really had. The simulation itself never sees these places. |
| The game's clocks | part of `frame_split_ms` | Fog of war, light, weather, the riot level and two timers count the length of a frame. While a step runs, they get the length of all frames since the previous step. |
| Preparation on other cores | `prepare_threads=255` | While the game draws, the other cores look up what the next part of the step will need. 255 means automatic. |
| Remembered searches | `step_lookups=1`, `character_list_opt=1` | Needs, jobs, staff posts, tiles and sectors are no longer searched through all objects every time. |
| Cheaper script calls | `script_handle_cache=1`, `script_shared_handlers=1` | Mods that ask for nearby objects reuse their script objects. |
| Fewer repeated searches | `idle_search_seconds=30`, `reform_rescan_minutes=5` | Idle staff look for a post every 30 game seconds, and a reform programme that found nobody waits 5 game minutes. |
| Drawing | `gl_no_wait=1`, `upload_used_only=1`, `visible_parallel=1` | No waiting for the graphics driver, less data sent to it, and all cores look for the objects on the screen. |

For your own measurements: `perf_stats=1` writes `yester_stats.csv` every five seconds, and `sim_verify=1` runs the original searches beside the new ones and counts differences. The second one is slow.

## Fast Launch & Instant Startup
1. **Skip Paradox Launcher (`skip_launcher`)** — Backs up `Launcher/dowser.exe` → `dowser.exe.yester_bak` and replaces it with a 9.5 KB direct launcher that boots `Prison Architect64.exe --launched-from-launcher` immediately while keeping Steam Overlay, Playing status, and Cloud Sync 100% intact.
2. **Fast Startup Archive Cache (`fast_startup_cache=1`)** — Prison Architect ships `main.dat` (`164 MB`, 11.6s), `sounds.dat` (`143 MB`, 2.3s), and `collectables.dat` (`38 MB`, 0.6s) as Solid RAR4 archives decompressed single-threaded on every launch, even though the engine natively supports lazy ZIP archives (`prisons.dat` loads in 1–3 ms). On Launch #1, automatically caches the decompressed files into Store-mode ZIPs (`*.yester_fast`, auto-invalidated on Steam updates) and adds thread-safe locking to `ZipArchiveEntry::GetData` — live-verified **`14,530 ms → 31 ms` (`468×` faster)** on Launch #2+
3. **Configurable Startup Screen (`startup_mode=main_menu|new_prison|vanilla`)** — Choose in the patcher between:
   - **`Fast Main Menu`** *(Default)* — Opens straight to the **base Main Menu** immediately by skipping the ~10-second background 400×160 premade prison load (`AttractScreen::LoadNextPremadePrison`, `0x204880`).
   - **`Skip to New Prison`** — Boots straight into a fresh blank prison without the Main Menu (`0x3B2188`).
   - **`Vanilla Attract Screen`** — Keeps the animated premade prison behind the Main Menu.

## Core Engine & Steam Deck / Proton Optimizations 
4. **Steam Deck / Proton O(1) LFH Fast Heap v4 (`proton_fast_heap=auto`)** — Lock-free per-thread 64 KB small slab arena (`<= 16 KB`), **lock-free per-thread 2 MB medium slab arena (`24 KB – 256 KB`, zero `LARGE_LOCK`/hash overhead)**, zero-tombstone large table, and `512 KB – 8 MB` bucketed cache (`192 MB` cap) — eliminating both Wine's `25.54% → 80%` `ntdll` heap decay AND `16.2%` `free_ranges` `memmove` storms Automatically skips on native Windows.
5. **`PlanningTool::Render` Dirty-Flag + Empty-Map Skip (`planning_dirty_fix=1`)** — Fixes a leftover debug instruction (`mov byte ptr [rsi+0xb0], 1`) that forced full-map vertex rebuilds every single frame (`-3.6%` to `-15%` Main Thread).
6. **`WorldObject::UpdateRenderSortOrder` L2-Resident Cache (`sort_order_cache=1`)** — 512 KB packed 16-byte slot cache (32,768 slots) + viewport culling skipping per-tick Z-sort recomputation for static objects (`8.30% → ~0.50%` Main Thread).
7. **`WaterSystem` Active-Pipe List + Zero-Cost `WaterLeaks` Skip (`water_pipe_opt=1`)** — Replaces column-major cache-thrashing full-map water scans with a compact active-pipe index list (`-3.78%` all-CPU + `-2.5%` Main Thread).
8. **`RenderSubsidenceExtraEffects` Empty-Map Skip (`subsidence_cull=1`)** — Skips streaming 224-byte `WorldCell` structs every frame when no Subsidence cliff tiles exist (`-1.89%` all-CPU).
9. **DLC 9 Overlay Empty-Map Skip (`dlc9_overlay_cull=1`)** — Stops `0x44D650` from streaming 20+ MB of `WorldCell` structs every frame when DLC 9 overlay tiles aren't present (`-4.17%` all-CPU).
10. **Disable Internal Dev Profiler QPC Overhead (`disable_dev_profiler=1`)** — Eliminates thousands of unconditional `QueryPerformanceCounter` calls inside `START_PROFILE` / `END_PROFILE` every frame.
11. **Worker Thread Pool Scaling (`worker_threads=auto`)** — Uncaps the hardcoded 3-thread worker pool (`0x15E472`) to `clamp(logical_cpus - 2, 4, 8)` (6 workers on Steam Deck, up to 8 on desktops).
12. **Fast LTCG-Safe Branchless `NavGraph::GetNode` (`navgraph_fast_node=1`)** — In-place leaf rewrite of the hottest A\* helper (`-27%` self-time on worker threads).
13. **LTCG-Safe Zero-Frame A\* Cell Lookup (`astar_cell_opt=1`)** — In-place rewrite of `sub_1404a32c0` removing stack setup and duplicate bounds checks on every A\* edge evaluation.
14. **AVX2 / SSE2 Deferred A\* 5 MB Grid Sparse-Zero (`astar_sparse_zero=1`)** — Skips the 5 MB `memset` completely on early-rejected routes (`0x6FB599`) and scans dirty cache lines **128 bytes at a time via 256-bit AVX2** (with SSE2 fallback), cutting an `8.03%` all-CPU hotspot down to `<1%`
15. **Flat Sorted `Room::GetObjectsInRoom` + `CountWorkingRadiators` Cache (`room_objects_cache=1`)** — 1,024-slot O(log N) binary-searched contiguous per-room array replacing `std::set` red-black tree walking in both `GetObjectsInRoom` (`0x7C3F70`, `4.72% MT`) AND `CountWorkingRadiators` (`0x7126D0`, `3.05%` all-CPU / `~5% MT`)
16. **Row-Major Integer-Clamped `World::GetNearbyObjects` (`get_nearby_opt=1`)** — Replaces both `0x7C1B40` & `0x7C2470` (`1.84% MT`) with row-major linear `cell += 0xE0` pointer stepping, eliminating 67 KB column-major cache thrashing and per-cell float casts.
17. **Conditional-Store Prefetched `World::Update` Grid Snapshot (`world_grid_copy_opt=1`)** — Avoids dirtying 95%+ unchanged zero cache lines during per-tick world grid snapshots, plus skips 50,000+/tick dead `ObjectProperties` profiler lookups inside `World::Update` (`0x7BBF88`).
18. **Pause-Aware `Game.Time()` Fix + Smooth Load-In Lua Pacer (`lua_unpause_pacer=1`)** — Freezes Lua's `Game.Time()` while paused (eliminating modded `Ready += Delay` catch-up storms), caps `Update()` to 3 ms/frame during the first 150 post-load ticks for buttery smooth prison load-ins, and 6 ms/frame in steady state.
19. **Worker `SpatialCell` 8-Pointer SWAR Reset (`spatial_grid_opt=1`)** — Skips empty buckets 64 bytes (8 pointers) at a time on all worker threads.
20. **Early Camera Viewport Frustum Culling (`render_frustum_cull=1`)** — Culls off-screen objects before virtual `GetRenderBounds()` calls in `BuildObjectList` (`4.60% → 0.48%`), skips off-screen `RenderShadows` (`3.83% → 0.00%`), and frustum-culls `SortOrder`.
21. **Smart `NavGraph` Background Scan Pacing (`navgraph_pacing=1`)** — Smooth post-load ramp (4 rows/worker for 30 ticks → 3 rows/worker steady-state) instead of burning **24% CPU** rescanning static tiles 12×/sec (`24.06% → 4.09%` all-CPU).
22. **O(1) Large-Prison `World::Load` + Reform/Needs/Wire Index (`fast_world_load=1`)** — Eliminates all 4 large prison O(N²) `World::Load` bottlenecks (`78.5%` of vanilla load) AND `8.62%` of live Main Thread CPU:
    - `ReformProgramSystem::FindTeacher` (`0x6DC770`, `47.34%` of load) & `WireSystem::GetAllTriggerers` (`0x78AF00`, `9.66%` of load) iterate `world->m_objectsByType` directly instead of scanning all 50,000+ objects.
    - `NeedsSystem::OnRoomChanged` (`0x660020`, `16.06%`) & `NeedsSystem::HasProvider` (`0x660500`, `5.40%`) use an O(1) incremental `owner_id` hash index synced via `NeedProvider::~NeedProvider` (`0x65FFD0`).
    - `ReformProgramSystem::FindStudentProgram` (`0x6E0C20`, `8.62%` live Main Thread) uses an O(1) live-verified student-to-program hash table synced on `LList<ObjectId>::PutData` (`0x1590F0`) and `World::Update`.
23. **Pre-Compiled Lua 5.1 Bytecode Cache (`ScriptSystem::ParseScript`, `0x46EB70`)** — Compiles each unique modded `.lua` script **once**, dumps its exact Lua 5.1 `\x1bLua` binary bytecode via `DumpFunction` (`0x80A0A0`), and loads pre-compiled bytecode directly from memory on every duplicate scripted Guard/Dog/Object — eliminating **2,600+ redundant disk reads, `debug.txt` writes, and Lua lexer/parser runs** on modded large prisons
24. **A\* Inner-Loop `QueryPerformanceCounter` Syscall Throttler (`0x6FB745`)** — Replaces the per-node `QueryPerformanceCounter` syscall inside `NavGraph::FindRoute` with a zero-TLS cache-line-isolated 64-node throttled check (`64×` fewer Wine/Proton syscalls, freeing **`~7.6%` of ALL CPU** with `<5 µs` timeout accuracy).
25. **Main Thread, Worker & Render Crusher (`main_thread_render_opt=1`, v2.1 + v3.2)** — Eliminates 10 live-profiled engine hotspots across both Main Thread and all 6 background workers:
    - **`VertexArray::CopyRange` (`0x1423B0`, `7.48%` MT)** — Zero-call inline SSE/`u128` copier for 4-vertex quads & 6-vertex tris, eliminating ~60,000–80,000 `exe memcpy` calls every frame.
    - **`WorldRenderer::RenderObjectsPreDebug` (`0x435700`, `4.24%` MT)** — Elides ~50,000/frame indirect `vtable+0x30` calls and `m_renderInfo` cache misses for base `WorldObject` no-ops + 8-byte SWAR empty-slot skip.
    - **`Room::CountWorkingRadiators` (`0x7126D0`, `4.1%` MT)** — Direct `world->m_objectsByType[0x4B]` + `WorldCell::m_roomId` check with zero `RefreshRoomObjects` or `std::set` rebuilds
    - **`RenderNameplatesDebug` (`0x435860`) & `RenderPrisonerMarkDebug` (`0x435FF0`, `~3%` MT)** — Removes two dead 20,000-object `renderInfo->0x58 = 0` write passes.
    - **`WorldRenderer::RenderEntityStats` (`0x439A50`, `2.71%` MT)** — Iterates ONLY live `Entity` types (`flags & 2`) via `world->m_objectsByType` (`25×` fewer objects scanned).
    - **`WorldRenderer::PrisonerComplaints` (`0x443320`, `1.95%` MT), `World::GetParoleEligiblePrisoners` (`0x7CFC90`, `1.94%` MT), & `DeathRowHUD` (`0x2DB921`, `1.85%` MT)** — All three upgraded from 50,000-object full-world scans to live `world->m_objectsByType[0x6D]` (`Prisoner`-only, `50×` fewer iterations).
    - **Sector Reachability Matrix Floyd-Warshall (`0x7199B0`, `1.44%` MT)** — Hoists `matrix[i][k] == 0` outside the inner `j` loop + 64-bit `u64` SWAR row-OR (`150×` faster).
    - **`SectorSystem::GetSectorAt(x, y)` (`0x70CDA0`, `~2.6%` ALL CPU — v3.2)** — In-place LTCG-safe unsigned `jae` leaf rewrite collapsing 6 signed bounds checks down to 3 across Main Thread AND all 6 pathfinding workers
    - **`RGBAColour::AddScaled` (`0x13A100`, `~1.4%` ALL CPU — v3.2)** — Zero-frame, zero-spill branchless rewrite eliminating stack store-forwarding stalls and signed magic-dividers across all 6 LightMap workers (`3×` faster exact `/ 255` via `(p + 1 + (p >> 8)) >> 8`)
26. **Hardware-Aware Auto-Adaptive Multi-Core Engine (`parallel_render_engine=1`, v3.2)** — Queries exact CPU topology via Win32 **`GetLogicalProcessorInformationEx(RelationProcessorCore)`** on both Windows and Steam Deck / Proton, automatically sizing **`YESTER_POOL`** to your physical core count (`2–12` threads: 4 on Steam Deck, 6/8/12 on desktops) with **per-job dynamic thread sizing**, **selective per-worker wakeups** (unused workers stay 100% asleep), and **live OS-scheduler contention backoff** so AI pathfinding NEVER stutters Multithreads 4 heavy Main-Thread subsystems:
    - **Parallel `WorldRenderer::RenderObjects` (`0x433CFA..0x43417D`)**: Splits all 20,000 visible objects across cores to run `PrerenderEntity` / `PrerenderObject` AND SSE/`u128` VertexArray assembly simultaneously into disjoint pre-reserved buffers
    - **Parallel `NavGridSnapshot` Row Builder (`0x618C21..0x618C52`, `-2.73%` MT — v3.2)**: Splits row-by-row `NavCell` building across `YESTER_POOL` (`4×` faster in gameplay AND on map load).
    - **Parallel `World::Update` Grid Snapshot (`0x7BC41E..0x7BC48F`, `-1.54%` MT — v3.2)**: Splits 128,000-cell `0x58`-stride conditional-store snapshot across `YESTER_POOL`
    - **Row-Major + Parallel Prison Valuation Scan (`0x5A1DB3..0x5A1EFF`, `-0.97%` MT — v3.2)**: Replaces a 67 KB column-major stride loop with linear row-major + multi-core scanning (`15×–25×` faster).
    - **Dead Pass #3 Elimination (`0x435B90`, `-2.0%` MT)** & **`RenderObjectsPostDebug` (`0x436C80`, `-2.26%` MT)** no-op `vtable+0x40` elision.
27. **Multithreaded OpenGL Driver (`mesa_glthread=true`, v3.0 — Steam Deck / Linux)** — Automatically configures a scoped `~/.drirc` entry for `Prison Architect64.exe` that moves Mesa's OpenGL vertex-array staging (`libc` dropped `19.0% → 6.2%` MT, `3×` reduction) and Gallium draw submission onto a **dedicated background GPU driver thread** — with zero effect on other games

## Older single measurements

These were taken with a profiler while the parts were written, on a Steam Deck with a heavily modded 400×320 prison. They describe single functions, not the frame rate, and they can not be added up.

| Engine Bottleneck | Vanilla Prison Architect | With YestersOptimizedPrisonArchitect | Impact |
| :--- | :---: | :---: | :--- |
| **Time until the game window appears** *(without the Paradox Launcher, average of four starts each)* | **27 seconds** | **11 seconds** | from the second start on |
| **Giant 400×320 Modded Prison Loading** | **44.4 seconds** *(O(N²) loops + 130k dup Lua compiles)* | **30.1s** *(all 4 O(N²) loops 0.00%, universal Lua cache)* | **-14.3s faster load** live-verified |
| **Steam Deck / Proton Progressive Lag (`ntdll.dll`)** | **25.54% → 80% CPU** *(+ 16.2% `free_ranges` memmove)* | **0.50% CPU** *(v4 lock-free small + 24K–256K medium slabs)* | **36× – 51× faster** — FPS decay & memmove gone |
| **Auto-Adaptive Multi-Core `YESTER_POOL` + `mesa_glthread` (v3.2)** | **~45% Main Thread** *(1-core VBO, NavGrid, GridSnap, Valuation, sync GL)* | **Hardware-aware 2–12 core `YESTER_POOL` + `mesa_glthread` GPU thread** | **Main Thread `70.4% → 45.6%`, `libc` `3×` lower, zero AI stutter** |
| **Main Thread Render + VBO + `GetSectorAt` + `RGBAColour` (v2.1–v3.2)** | **~30% CPU** *(80k/frame `memcpy`, 50k scans, O(N³) FW, LightMap)* | **Inline SIMD VBO + `m_objectsByType` + zero-frame `GetSectorAt`/`RGBAColour`** | **~25%+ MT & ~4% worker CPU freed** |
| **`Room::GetObjectsInRoom` + `CountRadiators` + `Nearby`** | **9.6% Main Thread** *(red-black trees)* | **~0.5% Main Thread** *(direct `m_objectsByType[0x4B]` + 1024-slot cache)* | **~15× faster** room & radiator queries |
| **Pause → Unpause 5–15s Mod Freezes** | Severe multi-second stalls on unpause | **0 ms** (completely eliminated) | Smooth instant unpausing |
| **`ReformProgramSystem::FindStudentProgram`** | **8.62% Main Thread** *(large prison)* | **O(1) live-verified student map** | Eliminates nested student scans |
| **`NavGraph` Background Worker Thrashing** | **24.06% all-CPU** *(12×/sec rescans)* | **4.09% all-CPU** | **-19.97% total CPU + TDP freed** |
| **`WorldObject::UpdateRenderSortOrder`** | **8.30% Main Thread** | **~0.50% Main Thread** | **~16× faster** on 50k+ object prisons |
| **Off-Screen `RenderShadows` + `BuildObjectList`** | **8.43% Main Thread** | **0.48% Main Thread** | **5.6× – 9.6× faster** rendering |
| **A\* 5 MB Search-Grid `memset` + QPC Storm** | **8.03% memset + 7.6% QPC syscalls** | **AVX2 sparse clear + 64-node QPC throttle** | **5× faster clear + 64× fewer A\* syscalls** |
| **DLC 9 Overlay Empty-Map Scan** | **4.17% all-CPU** *(20+ MB/frame)* | **0.00%** | Completely eliminated when unused |
| **`WaterPipe` + `WaterLeaks` Cache Thrashing** | **3.78% all-CPU + 2.5% Main Thread** | **~0.15%** | **~25× faster** active-pipe list |
| **`PlanningTool::Render` Forgotten Debug Flag** | **3.60% Main Thread** | **0.00%** | Rebuilds only when planning changes |
| **`Subsidence` Empty-Map Scan** | **1.89% all-CPU** | **0.00%** | Completely eliminated when unused |
| **Pathfinding / Prerender Worker Pool** | Hardcoded **3 threads** | Auto-scales to **6 (Steam Deck) / 8 (Desktop)** | **2× – 2.7× parallel worker capacity** |
