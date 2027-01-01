use eframe::egui;
use std::fs;
use std::path::{Path, PathBuf};

const EMBEDDED_GLU32_DLL: &[u8] = include_bytes!("../../dll/glu32.dll");
const EMBEDDED_DOWSER_BYPASS_EXE: &[u8] = include_bytes!("../../dowser_bypass/dowser_bypass.exe");
const TYRS_PATCH_URL: &str = "https://github.com/Tyr077/tyrs-prison-architect-community-patch";
const OZONE_FIXES_URL: &str = "https://steamcommunity.com/sharedfiles/filedetails/?id=2978340955";
const OZONE_EXTRAS_URL: &str = "https://steamcommunity.com/sharedfiles/filedetails/?id=3147736039";
const PROTON_LAUNCH_OPT: &str = r#"WINEDLLOVERRIDES="glu32=n,b" %command%"#;

#[derive(Clone, Debug, PartialEq)]
struct PatchConfig {
    proton_fast_heap: String, // "auto", "on", "off"
    planning_dirty_fix: bool,
    subsidence_cull: bool,
    disable_dev_profiler: bool,
    worker_threads: u32,      // 0 = auto, 3 = vanilla, 4..=12
    navgraph_fast_node: bool,
    world_grid_copy_opt: bool,
    sort_order_cache: bool,
    water_pipe_opt: bool,
    lua_unpause_pacer: bool,
    spatial_grid_opt: bool,
    astar_cell_opt: bool,
    render_frustum_cull: bool,
    dlc9_overlay_cull: bool,
    astar_sparse_zero: bool,
    room_objects_cache: bool,
    get_nearby_opt: bool,
    fast_world_load: bool,
    main_thread_render_opt: bool,
    parallel_render_engine: bool,
    multicore_simulation: bool, // v3.3: spread steps, several cores, faster lookups
    mesa_glthread: bool,
    fast_startup_cache: bool,
    startup_mode: String, // "main_menu", "new_prison", "vanilla"
    skip_launcher: bool,
    navgraph_pacing: bool,
}

impl PatchConfig {
    fn recommended() -> Self {
        Self {
            proton_fast_heap: "auto".into(),
            planning_dirty_fix: true,
            subsidence_cull: true,
            disable_dev_profiler: true,
            worker_threads: 0,
            navgraph_fast_node: true,
            world_grid_copy_opt: true,
            sort_order_cache: true,
            water_pipe_opt: true,
            lua_unpause_pacer: true,
            spatial_grid_opt: true,
            astar_cell_opt: true,
            render_frustum_cull: true,
            dlc9_overlay_cull: true,
            astar_sparse_zero: true,
            room_objects_cache: true,
            get_nearby_opt: true,
            fast_world_load: true,
            main_thread_render_opt: true,
            parallel_render_engine: true,
            multicore_simulation: true,
            mesa_glthread: true,
            fast_startup_cache: true,
            startup_mode: "main_menu".into(),
            skip_launcher: true,
            navgraph_pacing: true,
        }
    }

    fn heap_only() -> Self {
        Self {
            proton_fast_heap: "auto".into(),
            planning_dirty_fix: false,
            subsidence_cull: false,
            disable_dev_profiler: false,
            worker_threads: 3,
            navgraph_fast_node: false,
            world_grid_copy_opt: false,
            sort_order_cache: false,
            water_pipe_opt: false,
            lua_unpause_pacer: false,
            spatial_grid_opt: false,
            astar_cell_opt: false,
            render_frustum_cull: false,
            dlc9_overlay_cull: false,
            astar_sparse_zero: false,
            room_objects_cache: false,
            get_nearby_opt: false,
            fast_world_load: false,
            main_thread_render_opt: false,
            parallel_render_engine: false,
            multicore_simulation: false,
            mesa_glthread: false,
            fast_startup_cache: false,
            startup_mode: "vanilla".into(),
            skip_launcher: false,
            navgraph_pacing: false,
        }
    }

    fn to_ini(&self) -> String {
        let wt = if self.worker_threads == 0 {
            "auto".to_string()
        } else {
            self.worker_threads.to_string()
        };
        format!(
            "# YestersOptimizedPrisonArchitect v3.4.1\n\
             # Compatible with Tyr's Prison Architect Community Patch (before or after):\n\
             # {TYRS_PATCH_URL}\n\n\
             proton_fast_heap={}\n\
             planning_dirty_fix={}\n\
             subsidence_cull={}\n\
             disable_dev_profiler={}\n\
             worker_threads={}\n\
             navgraph_fast_node={}\n\
             world_grid_copy_opt={}\n\
             sort_order_cache={}\n\
             water_pipe_opt={}\n\
             lua_unpause_pacer={}\n\
             spatial_grid_opt={}\n\
             astar_cell_opt={}\n\
             render_frustum_cull={}\n\
             dlc9_overlay_cull={}\n\
             astar_sparse_zero={}\n\
             room_objects_cache={}\n\
             get_nearby_opt={}\n\
             fast_world_load={}\n\
             main_thread_render_opt={}\n\
             parallel_render_engine={}\n\
             multicore_simulation={}\n\
             mesa_glthread={}\n\
             fast_startup_cache={}\n\
             startup_mode={}\n\
             navgraph_pacing={}\n",
            self.proton_fast_heap,
            if self.planning_dirty_fix { 1 } else { 0 },
            if self.subsidence_cull { 1 } else { 0 },
            if self.disable_dev_profiler { 1 } else { 0 },
            wt,
            if self.navgraph_fast_node { 1 } else { 0 },
            if self.world_grid_copy_opt { 1 } else { 0 },
            if self.sort_order_cache { 1 } else { 0 },
            if self.water_pipe_opt { 1 } else { 0 },
            if self.lua_unpause_pacer { 1 } else { 0 },
            if self.spatial_grid_opt { 1 } else { 0 },
            if self.astar_cell_opt { 1 } else { 0 },
            if self.render_frustum_cull { 1 } else { 0 },
            if self.dlc9_overlay_cull { 1 } else { 0 },
            if self.astar_sparse_zero { 1 } else { 0 },
            if self.room_objects_cache { 1 } else { 0 },
            if self.get_nearby_opt { 1 } else { 0 },
            if self.fast_world_load { 1 } else { 0 },
            if self.main_thread_render_opt { 1 } else { 0 },
            if self.parallel_render_engine { 1 } else { 0 },
            if self.multicore_simulation { 1 } else { 0 },
            if self.mesa_glthread { 1 } else { 0 },
            if self.fast_startup_cache { 1 } else { 0 },
            self.startup_mode,
            if self.navgraph_pacing { 1 } else { 0 },
        )
    }

    fn load_from_ini(path: &Path) -> Option<Self> {
        let txt = fs::read_to_string(path).ok()?;
        let mut cfg = Self::recommended();
        for raw in txt.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                let v = v.trim();
                let b = matches!(v, "1" | "true" | "on" | "yes");
                match k {
                    "proton_fast_heap" => cfg.proton_fast_heap = v.to_string(),
                    "planning_dirty_fix" => cfg.planning_dirty_fix = b,
                    "subsidence_cull" => cfg.subsidence_cull = b,
                    "disable_dev_profiler" => cfg.disable_dev_profiler = b,
                    "worker_threads" => {
                        cfg.worker_threads = if v == "auto" {
                            0
                        } else {
                            v.parse().unwrap_or(0)
                        };
                    }
                    "navgraph_fast_node" => cfg.navgraph_fast_node = b,
                    "world_grid_copy_opt" => cfg.world_grid_copy_opt = b,
                    "sort_order_cache" => cfg.sort_order_cache = b,
                    "water_pipe_opt" => cfg.water_pipe_opt = b,
                    "lua_unpause_pacer" => cfg.lua_unpause_pacer = b,
                    "spatial_grid_opt" => cfg.spatial_grid_opt = b,
                    "astar_cell_opt" => cfg.astar_cell_opt = b,
                    "render_frustum_cull" => cfg.render_frustum_cull = b,
                    "dlc9_overlay_cull" => cfg.dlc9_overlay_cull = b,
                    "astar_sparse_zero" => cfg.astar_sparse_zero = b,
                    "room_objects_cache" => cfg.room_objects_cache = b,
                    "get_nearby_opt" => cfg.get_nearby_opt = b,
                    "fast_world_load" => cfg.fast_world_load = b,
                    "main_thread_render_opt" => cfg.main_thread_render_opt = b,
                    "parallel_render_engine" => cfg.parallel_render_engine = b,
                    "multicore_simulation" => cfg.multicore_simulation = b,
                    "mesa_glthread" => cfg.mesa_glthread = b,
                    "fast_startup_cache" => cfg.fast_startup_cache = b,
                    "startup_mode" => {
                        cfg.startup_mode = match v {
                            "vanilla" | "0" => "vanilla".into(),
                            "new_prison" | "2" => "new_prison".into(),
                            _ => "main_menu".into(),
                        };
                    }
                    "skip_attract_screen" => {
                        cfg.startup_mode = if b { "main_menu".into() } else { "vanilla".into() };
                    }
                    "navgraph_pacing" => cfg.navgraph_pacing = b,
                    _ => {}
                }
            }
        }
        Some(cfg)
    }
}

#[derive(Default, Clone)]
struct InstallStatus {
    exe_exists: bool,
    tyrs_detected: bool,
    dll_installed: bool,
    skip_launcher_active: bool,
    last_log: String,
}

/// Is this `glu32.dll` one of ours? Every version carries the name of its settings file.
fn is_our_dll(path: &Path) -> bool {
    const NAME: &[u8] = b"yester_perf.ini";
    fs::read(path).is_ok_and(|bytes| bytes.windows(NAME.len()).any(|w| w == NAME))
}

fn is_dowser_bypass_installed(dir: &Path) -> bool {
    let dowser = dir.join("Launcher").join("dowser.exe");
    let Ok(meta) = fs::metadata(&dowser) else {
        return false;
    };
    if meta.len() == 0 || meta.len() > 131_072 {
        return false;
    }
    let Ok(bytes) = fs::read(&dowser) else {
        return false;
    };
    bytes
        .windows(b"YESTER_DOWSER_BYPASS_V1".len())
        .any(|w| w == b"YESTER_DOWSER_BYPASS_V1")
}

fn detect_tyrs_section(exe_path: &Path) -> bool {
    let Ok(data) = fs::read(exe_path) else {
        return false;
    };
    if data.len() < 0x100 || &data[0..2] != b"MZ" {
        return false;
    }
    let pe_off = u32::from_le_bytes([data[0x3c], data[0x3d], data[0x3e], data[0x3f]]) as usize;
    if pe_off + 24 >= data.len() || &data[pe_off..pe_off + 4] != b"PE\0\0" {
        return false;
    }
    let nsec = u16::from_le_bytes([data[pe_off + 6], data[pe_off + 7]]) as usize;
    let opt_sz = u16::from_le_bytes([data[pe_off + 20], data[pe_off + 21]]) as usize;
    let sec_off = pe_off + 24 + opt_sz;
    for i in 0..nsec {
        let o = sec_off + i * 40;
        if o + 8 > data.len() {
            break;
        }
        if data[o..o + 5] == *b".tyrs" {
            return true;
        }
    }
    false
}

fn inspect_dir(dir: &Path) -> InstallStatus {
    let exe = dir.join("Prison Architect64.exe");
    let dll = dir.join("glu32.dll");
    let log = dir.join("yester_perf.log");
    let exe_exists = exe.is_file();
    let tyrs_detected = if exe_exists {
        detect_tyrs_section(&exe)
    } else {
        false
    };
    let last_log = fs::read_to_string(&log).unwrap_or_default();
    InstallStatus {
        exe_exists,
        tyrs_detected,
        dll_installed: is_our_dll(&dll),
        skip_launcher_active: is_dowser_bypass_installed(dir),
        last_log,
    }
}

fn find_pa_dir() -> PathBuf {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(&home);
        candidates.push(h.join(".local/share/Steam/steamapps/common/Prison Architect"));
        candidates.push(h.join(".steam/steam/steamapps/common/Prison Architect"));
        // Parse libraryfolders.vdf
        let vdf = h.join(".local/share/Steam/steamapps/libraryfolders.vdf");
        if let Ok(txt) = fs::read_to_string(vdf) {
            for line in txt.lines() {
                if let Some(pos) = line.find("\"path\"") {
                    let rest = &line[pos + 6..];
                    let parts: Vec<&str> = rest.split('"').collect();
                    if parts.len() >= 2 {
                        let p = parts[1].replace("\\\\", "\\");
                        candidates.push(PathBuf::from(p).join("steamapps/common/Prison Architect"));
                    }
                }
            }
        }
    }
    // Check Steam Deck SD cards under /run/media
    if let Ok(rd) = fs::read_dir("/run/media") {
        for e in rd.flatten() {
            let p = e.path();
            candidates.push(p.join("steamapps/common/Prison Architect"));
            if let Ok(sub) = fs::read_dir(&p) {
                for se in sub.flatten() {
                    candidates.push(se.path().join("steamapps/common/Prison Architect"));
                }
            }
        }
    }
    // Windows default paths
    candidates.push(PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\common\Prison Architect"));
    candidates.push(PathBuf::from(r"C:\Program Files\Steam\steamapps\common\Prison Architect"));

    for c in candidates {
        if c.join("Prison Architect64.exe").is_file() {
            return c;
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/deck".into());
    PathBuf::from(home).join(".local/share/Steam/steamapps/common/Prison Architect")
}

fn apply_dowser_setting(dir: &Path, skip_launcher: bool) -> Result<&'static str, String> {
    let launcher_dir = dir.join("Launcher");
    let dowser = launcher_dir.join("dowser.exe");
    let bak = launcher_dir.join("dowser.exe.yester_bak");
    let tmp = launcher_dir.join("dowser.exe.tmp");
    if skip_launcher {
        if !dowser.is_file() && !bak.is_file() {
            return Ok("Launcher/dowser.exe not found (skipped)");
        }
        // Anything that is not our replacement is Paradox's own file, perhaps a newer one after
        // a Steam update: that is what uninstalling must bring back.
        if dowser.is_file() && !is_dowser_bypass_installed(dir) {
            fs::rename(&dowser, &bak)
                .map_err(|e| format!("Failed to back up Launcher/dowser.exe: {e}"))?;
        }
        let installed = fs::write(&tmp, EMBEDDED_DOWSER_BYPASS_EXE).and_then(|_| fs::rename(&tmp, &dowser));
        if let Err(e) = installed {
            let _ = fs::remove_file(&tmp);
            if !dowser.is_file() {
                let _ = fs::rename(&bak, &dowser);
            }
            return Err(format!("Failed to install {}: {e}", dowser.display()));
        }
        Ok("Skip Paradox Launcher ENABLED")
    } else if bak.is_file() {
        if dowser.is_file() && !is_dowser_bypass_installed(dir) {
            // Steam has already put the original back.
            let _ = fs::remove_file(&bak);
            return Ok("Paradox Launcher unchanged");
        }
        fs::rename(&bak, &dowser)
            .map_err(|e| format!("Failed to restore original Launcher/dowser.exe: {e}"))?;
        Ok("Original Paradox Launcher restored")
    } else {
        Ok("Paradox Launcher unchanged")
    }
}

fn apply_mesa_glthread_drirc(enable: bool) -> &'static str {
    let Some(home) = std::env::var_os("HOME") else {
        return "mesa_glthread skipped (no HOME)";
    };
    let drirc = PathBuf::from(home).join(".drirc");
    const MARKER: &str = "<!-- YestersOptimizedPrisonArchitect mesa_glthread -->";
    let existing = fs::read_to_string(&drirc).unwrap_or_default();

    if enable {
        if existing.contains(MARKER) {
            return "OpenGL mesa_glthread=true ACTIVE";
        }
        let app_block = format!(
            "        {MARKER}\n        <application name=\"Prison Architect\" executable=\"Prison Architect64.exe\">\n            <option name=\"mesa_glthread\" value=\"true\" />\n        </application>\n"
        );
        let new_content = if existing.trim().is_empty() {
            format!(
                "<driconf>\n    <device>\n{app_block}    </device>\n</driconf>\n"
            )
        } else if let Some(pos) = existing.rfind("</device>") {
            let mut s = String::with_capacity(existing.len() + app_block.len());
            s.push_str(&existing[..pos]);
            s.push_str(&app_block);
            s.push_str(&existing[pos..]);
            s
        } else {
            return "OpenGL mesa_glthread skipped (custom ~/.drirc)";
        };
        if fs::write(&drirc, new_content).is_ok() {
            "OpenGL mesa_glthread=true ENABLED (~/.drirc)"
        } else {
            "OpenGL mesa_glthread write failed"
        }
    } else if existing.contains(MARKER) {
        // Remove our managed block; delete ~/.drirc if it was purely our generated file
        let mut out_lines = Vec::new();
        let mut skip = 0usize;
        for line in existing.lines() {
            if line.contains(MARKER) {
                skip = 4;
            }
            if skip > 0 {
                skip -= 1;
                continue;
            }
            out_lines.push(line);
        }
        let cleaned = out_lines.join("\n");
        if !cleaned.contains("<application") {
            let _ = fs::remove_file(&drirc);
        } else {
            let _ = fs::write(&drirc, format!("{cleaned}\n"));
        }
        "OpenGL mesa_glthread removed"
    } else {
        "OpenGL mesa_glthread off"
    }
}

fn apply_patch(dir: &Path, cfg: &PatchConfig) -> Result<String, String> {
    if !dir.join("Prison Architect64.exe").is_file() {
        return Err(format!(
            "Prison Architect64.exe not found in {}",
            dir.display()
        ));
    }
    let dll_path = dir.join("glu32.dll");
    let dll_tmp = dir.join("glu32.dll.tmp");
    let ini_path = dir.join("yester_perf.ini");
    if dll_path.is_file() && !is_our_dll(&dll_path) {
        // Somebody else's file: keep it, uninstalling brings it back.
        fs::rename(&dll_path, dir.join("glu32.dll.yester_bak"))
            .map_err(|e| format!("Failed to back up the existing {}: {e}", dll_path.display()))?;
    }
    fs::write(&dll_tmp, EMBEDDED_GLU32_DLL)
        .map_err(|e| format!("Failed to write {}: {e}", dll_tmp.display()))?;
    fs::rename(&dll_tmp, &dll_path)
        .map_err(|e| format!("Failed to install {}: {e}", dll_path.display()))?;
    fs::write(&ini_path, cfg.to_ini())
        .map_err(|e| format!("Failed to write {}: {e}", ini_path.display()))?;
    let launcher_note = apply_dowser_setting(dir, cfg.skip_launcher)?;
    let gl_note = apply_mesa_glthread_drirc(cfg.mesa_glthread);
    Ok(format!(
        "v3.4.1 is installed in {}. The first start takes about 15 seconds longer, every start after that is faster. ({launcher_note}; {gl_note})",
        dir.display()
    ))
}

fn revert_patch(dir: &Path) -> Result<String, String> {
    let mut removed = Vec::new();
    let dll = dir.join("glu32.dll");
    if is_our_dll(&dll) {
        fs::remove_file(&dll).map_err(|e| format!("Failed to remove {}: {e}", dll.display()))?;
        removed.push("glu32.dll");
    }
    let foreign = dir.join("glu32.dll.yester_bak");
    if foreign.is_file() && !dll.is_file() {
        fs::rename(&foreign, &dll).map_err(|e| format!("Failed to restore {}: {e}", dll.display()))?;
    }
    for name in [
        "glu32.dll.tmp",
        "yester_perf.ini",
        "yester_perf.log",
        "yester_stats.csv",
        "pa_fastheap.log",
        "main.dat.yester_fast",
        "sounds.dat.yester_fast",
        "collectables.dat.yester_fast",
        "main.dat.yester_fast.tmp",
        "sounds.dat.yester_fast.tmp",
        "collectables.dat.yester_fast.tmp",
    ] {
        let p = dir.join(name);
        if p.is_file() {
            fs::remove_file(&p).map_err(|e| format!("Failed to remove {}: {e}", p.display()))?;
            removed.push(name);
        }
    }
    let restored_launcher = apply_dowser_setting(dir, false)? == "Original Paradox Launcher restored";
    let _ = apply_mesa_glthread_drirc(false);
    if removed.is_empty() && !restored_launcher {
        Ok("Patcher files were already absent — nothing to revert.".into())
    } else {
        let mut msg = String::from("Reverted cleanly");
        if !removed.is_empty() {
            msg.push_str(&format!(" (removed: {})", removed.join(", ")));
        }
        if restored_launcher {
            msg.push_str(" + restored original Paradox Launcher");
        }
        msg.push('.');
        Ok(msg)
    }
}

struct PatcherApp {
    game_dir: String,
    cfg: PatchConfig,
    status: InstallStatus,
    message: String,
    is_error: bool,
    show_log: bool,
}

impl PatcherApp {
    fn new(initial_dir: PathBuf) -> Self {
        let status = inspect_dir(&initial_dir);
        let mut cfg = PatchConfig::load_from_ini(&initial_dir.join("yester_perf.ini"))
            .unwrap_or_else(PatchConfig::recommended);
        if initial_dir.join("yester_perf.ini").is_file() {
            cfg.skip_launcher = status.skip_launcher_active;
        }
        Self {
            game_dir: initial_dir.to_string_lossy().to_string(),
            cfg,
            status,
            message: String::new(),
            is_error: false,
            show_log: false,
        }
    }

    fn refresh(&mut self) {
        self.status = inspect_dir(Path::new(&self.game_dir));
    }
}

impl eframe::App for PatcherApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading("YestersOptimizedPrisonArchitect");
                ui.label(
                    egui::RichText::new("v3.4.1 — Multi-Core Simulation, Smooth Movement & Instant Startup")
                        .weak()
                        .size(13.0),
                );
                ui.add_space(6.0);

                // Recommended companions: they fix the game's bugs, this patch makes it fast
                egui::Frame::group(ui.style())
                    .fill(egui::Color32::from_rgb(28, 38, 52))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("Recommended together with this patch — they fix the game's bugs, this one its speed:")
                                .strong()
                                .color(egui::Color32::from_rgb(130, 200, 255)),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.hyperlink_to("Tyr's Community Patch (GitHub)", TYRS_PATCH_URL);
                            ui.label("— bug fixes in the game program, before or after this patch");
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.hyperlink_to("Ozone's Fixes & Qol All-In-One (Workshop)", OZONE_FIXES_URL);
                            ui.label("— the big bug fix mod, last in your mod list");
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.hyperlink_to("Ozone's Fixes & Qol Extras Add-on (Workshop)", OZONE_EXTRAS_URL);
                            ui.label("— optional small fixes, needs the mod above; read its note about alerts");
                        });
                    });

                ui.add_space(8.0);

                // Game Directory & Status
                ui.horizontal(|ui| {
                    ui.label("Prison Architect Folder:");
                    if ui
                        .add(egui::TextEdit::singleline(&mut self.game_dir).desired_width(420.0))
                        .changed()
                    {
                        self.refresh();
                    }
                    if ui.button("Auto-Detect").clicked() {
                        self.game_dir = find_pa_dir().to_string_lossy().to_string();
                        self.refresh();
                    }
                });

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if self.status.exe_exists {
                        ui.colored_label(
                            egui::Color32::from_rgb(110, 230, 130),
                            "✔ Prison Architect64.exe found",
                        );
                    } else {
                        ui.colored_label(
                            egui::Color32::from_rgb(240, 100, 100),
                            "✖ Prison Architect64.exe NOT found",
                        );
                    }
                    ui.separator();
                    if self.status.tyrs_detected {
                        ui.colored_label(
                            egui::Color32::from_rgb(130, 200, 255),
                            "✔ Tyr's Community Patch: Detected (Compatible!)",
                        );
                    } else {
                        ui.label("○ Tyr's Community Patch: Not detected");
                    }
                    ui.separator();
                    if self.status.dll_installed {
                        ui.colored_label(
                            egui::Color32::from_rgb(110, 230, 130),
                            "✔ Yester's Patch: INSTALLED",
                        );
                    } else {
                        ui.label("○ Yester's Patch: Not installed");
                    }
                    ui.separator();
                    if self.status.skip_launcher_active {
                        ui.colored_label(
                            egui::Color32::from_rgb(110, 230, 130),
                            "✔ Skip Launcher: ACTIVE",
                        );
                    } else {
                        ui.label("○ Skip Launcher: Off");
                    }
                });

                ui.add_space(8.0);
                ui.separator();

                // Presets
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Presets:").strong());
                    if ui.button("Recommended (Steam Deck / Proton)").clicked() {
                        self.cfg = PatchConfig::recommended();
                    }
                    if ui.button("Proton Fast-Heap Only").clicked() {
                        self.cfg = PatchConfig::heap_only();
                    }
                });

                ui.add_space(8.0);

                // Fast Launch & Instant Startup
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Fast Launch & Instant Startup")
                            .strong(),
                    );
                    ui.add_space(4.0);

                    ui.checkbox(
                        &mut self.cfg.skip_launcher,
                        "Skip Paradox Launcher (Launch directly into Prison Architect)",
                    );
                    ui.label(
                        egui::RichText::new("  Safely backs up Launcher/dowser.exe and launches Prison Architect64.exe directly (Steam Overlay & Cloud Sync stay intact; auto-restores on uncheck/revert).")
                            .weak()
                            .small(),
                    );

                    ui.checkbox(
                        &mut self.cfg.fast_startup_cache,
                        "Fast Startup Archive Cache (-14.5s Solid RAR Decompression!)",
                    );
                    ui.label(
                        egui::RichText::new("  Caches Solid RAR main.dat / sounds.dat / collectables.dat as instant lazy Store-ZIPs on Launch #1 (14.5s -> ~0.04s on Launch #2+).")
                            .weak()
                            .small(),
                    );

                    ui.horizontal(|ui| {
                        ui.label("Startup Screen:");
                        let sm_label = match self.cfg.startup_mode.as_str() {
                            "main_menu" => "Fast Main Menu (Instant base Main Menu, -10s!)",
                            "new_prison" => "Skip to New Prison (Straight into blank prison, -10s)",
                            _ => "Vanilla Attract Screen (Loads 400×160 premade prison, +10s)",
                        };
                        egui::ComboBox::from_id_salt("startup_mode")
                            .selected_text(sm_label)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.cfg.startup_mode,
                                    "main_menu".into(),
                                    "Fast Main Menu (Instant base Main Menu, -10s!)",
                                );
                                ui.selectable_value(
                                    &mut self.cfg.startup_mode,
                                    "new_prison".into(),
                                    "Skip to New Prison (Straight into blank prison, -10s)",
                                );
                                ui.selectable_value(
                                    &mut self.cfg.startup_mode,
                                    "vanilla".into(),
                                    "Vanilla Attract Screen (Loads 400×160 premade prison, +10s)",
                                );
                            });
                    });
                    ui.label(
                        egui::RichText::new("  Fast Main Menu opens the normal Main Menu immediately with an instant empty backdrop instead of blocking ~10s on a random 400×160 premade prison.")
                            .weak()
                            .small(),
                    );
                });

                ui.add_space(8.0);

                // Tier 1: Zero-Gameplay-Change Pure FPS & Proton Fixes
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Core Engine & Steam Deck / Proton Fixes")
                            .strong(),
                    );
                    ui.add_space(4.0);

                    ui.horizontal(|ui| {
                        ui.label("Steam Deck / Proton O(1) LFH Fast Heap:");
                        egui::ComboBox::from_id_salt("heap_mode")
                            .selected_text(&self.cfg.proton_fast_heap)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.cfg.proton_fast_heap, "auto".into(), "auto (ON on Proton/Deck)");
                                ui.selectable_value(&mut self.cfg.proton_fast_heap, "on".into(), "on (Force always)");
                                ui.selectable_value(&mut self.cfg.proton_fast_heap, "off".into(), "off");
                            });
                    });
                    ui.label(
                        egui::RichText::new("  Eliminates Wine/Proton's O(N) ntdll heap slowdown (fixes 25%->80% FPS drop over 10–30 mins).")
                            .weak()
                            .small(),
                    );

                    ui.checkbox(
                        &mut self.cfg.planning_dirty_fix,
                        "PlanningTool Dirty-Flag Fix (-4% to -15% Main Thread)",
                    );
                    ui.label(
                        egui::RichText::new("  Fixes engine bug that rebuilt all PlanningTool vertex buffers across every map tile every frame.")
                            .weak()
                            .small(),
                    );

                    ui.checkbox(
                        &mut self.cfg.subsidence_cull,
                        "Subsidence Extra Effects Empty-Map Skip (-2% to -8% Main Thread)",
                    );
                    ui.label(
                        egui::RichText::new("  Skips streaming all WorldCell structs every frame when map has no Subsidence cliff tiles.")
                            .weak()
                            .small(),
                    );

                    ui.checkbox(
                        &mut self.cfg.disable_dev_profiler,
                        "Disable Internal Dev Profiler QPC Overhead",
                    );
                    ui.label(
                        egui::RichText::new("  Stops unconditional QueryPerformanceCounter calls in START_PROFILE / END_PROFILE every frame.")
                            .weak()
                            .small(),
                    );

                    ui.checkbox(
                        &mut self.cfg.navgraph_fast_node,
                        "Fast Branchless A* NavGraph::GetNode (-11% Worker CPU hotspot)",
                    );
                    ui.checkbox(
                        &mut self.cfg.world_grid_copy_opt,
                        "Optimized Linear Prefetched World::Update Grid Snapshot (-3% Main Thread)",
                    );

                    ui.checkbox(
                        &mut self.cfg.sort_order_cache,
                        "Static WorldObject Sort-Order Cache (-7.5% Main Thread, huge on 50k+ object prisons)",
                    );
                    ui.label(
                        egui::RichText::new("  Skips recomputing render Z-order for unmoved furniture/items every tick; instant update on move/pickup.")
                            .weak()
                            .small(),
                    );

                    ui.checkbox(
                        &mut self.cfg.water_pipe_opt,
                        "WaterPipe Row-Major Cache Fix + Zero-Cost WaterLeaks Skip (-2.5% Main + -2.7% CPU)",
                    );
                    ui.label(
                        egui::RichText::new("  Fixes 17KB-stride column-major cache thrashing in WaterPipe and skips empty WaterLeaks render scans.")
                            .weak()
                            .small(),
                    );

                    ui.checkbox(
                        &mut self.cfg.lua_unpause_pacer,
                        "Pause-Aware Game.Time() Fix + QPC Lua Burst Pacer (Fixes Pause->Unpause Freezes!)",
                    );
                    ui.label(
                        egui::RichText::new("  Freezes Lua Game.Time() while paused (stops mod Ready+=Delay catch-up storms) + caps Update() to 6ms/frame.")
                            .weak()
                            .small(),
                    );

                    ui.checkbox(
                        &mut self.cfg.spatial_grid_opt,
                        "Worker SpatialCell 8-Ptr Cache-Line SWAR Reset (-3.2% Worker CPU)",
                    );
                    ui.checkbox(
                        &mut self.cfg.astar_cell_opt,
                        "LTCG-Safe Zero-Frame A* Cell Lookup Rewrite (Faster Pathfinding Workers)",
                    );
                    ui.checkbox(
                        &mut self.cfg.render_frustum_cull,
                        "Early Viewport Frustum Culling (RenderShadows + BuildObjectList + SortOrder, -9% CPU)",
                    );
                    ui.label(
                        egui::RichText::new("  Skips off-screen objects before virtual GetRenderBounds() calls, shadow prep, and sort-order hashing.")
                            .weak()
                            .small(),
                    );
                    ui.checkbox(
                        &mut self.cfg.dlc9_overlay_cull,
                        "DLC 9 Overlay Empty-Map Skip (-4.2% All CPU / -6% Main Thread)",
                    );
                    ui.label(
                        egui::RichText::new("  Stops streaming 20+ MB of WorldCells every frame when DLC 9 overlay tiles aren't present.")
                            .weak()
                            .small(),
                    );
                    ui.checkbox(
                        &mut self.cfg.astar_sparse_zero,
                        "AVX2/SSE2 Deferred A* 5MB Grid Sparse-Zero (-8% All CPU!)",
                    );
                    ui.label(
                        egui::RichText::new("  Skips 5MB memset on rejected routes and vector-scans dirty cache lines 128B at a time with AVX2.")
                            .weak()
                            .small(),
                    );
                    ui.checkbox(
                        &mut self.cfg.room_objects_cache,
                        "Flat Sorted Room::GetObjectsInRoom Cache (-4.7% Main Thread!)",
                    );
                    ui.label(
                        egui::RichText::new("  Replaces red-black tree walking & L3 cache misses with O(log N) binary search over contiguous per-room arrays.")
                            .weak()
                            .small(),
                    );
                    ui.checkbox(
                        &mut self.cfg.get_nearby_opt,
                        "Row-Major Integer-Clamped World::GetNearbyObjects (-1.8% Main Thread)",
                    );
                    ui.label(
                        egui::RichText::new("  Eliminates 67KB column-major stride thrashing, per-cell float casts, and repeated bounds checks.")
                            .weak()
                            .small(),
                    );
                    ui.checkbox(
                        &mut self.cfg.fast_world_load,
                        "Fast Loading of Large Prisons (World::Load, Reform, Needs & Wire Index)",
                    );
                    ui.label(
                        egui::RichText::new("  Removes four searches through all objects while a prison loads, plus direct lookups for reform students.")
                            .weak()
                            .small(),
                    );
                    ui.checkbox(
                        &mut self.cfg.main_thread_render_opt,
                        "Faster Drawing on the Main Thread (-22% to -26% Main Thread!)",
                    );
                    ui.label(
                        egui::RichText::new("  SIMD VertexArray::CopyRange, PreDebug no-op skip, dead 20k Nameplate/Mark resets, Entity/Prisoner-only scans & SWAR Floyd-Warshall.")
                            .weak()
                            .small(),
                    );
                    ui.checkbox(
                        &mut self.cfg.parallel_render_engine,
                        "Auto-Adaptive Multi-Core Engine (YESTER_POOL: RenderObjects + NavGrid + GridSnap + Valuation!)",
                    );
                    ui.label(
                        egui::RichText::new("  Multithreads 20,000-object Prerender + SIMD Vertex Assembly on several cores at once.")
                            .weak()
                            .small(),
                    );
                    ui.checkbox(
                        &mut self.cfg.multicore_simulation,
                        "Multi-Core Simulation + Smooth Movement (full speed in prisons with thousands of people)",
                    );
                    ui.label(
                        egui::RichText::new("  Spreads heavy simulation steps over several frames, prepares the next part on the other cores and shows people gliding between two steps.")
                            .weak()
                            .small(),
                    );
                    ui.checkbox(
                        &mut self.cfg.mesa_glthread,
                        "Multithreaded OpenGL Driver (mesa_glthread=true via ~/.drirc, -25% Main Thread!)",
                    );
                    ui.label(
                        egui::RichText::new("  Offloads Mesa OpenGL vertex-array staging & Gallium draw calls onto a dedicated CPU core (scoped only to Prison Architect64.exe).")
                            .weak()
                            .small(),
                    );
                    ui.checkbox(
                        &mut self.cfg.navgraph_pacing,
                        "Smart NavGraph Background Scan Pacing (Frees ~15–17% Total CPU + Steam Deck TDP!)",
                    );
                    ui.label(
                        egui::RichText::new("  Stops scaled workers from rescanning unchanged map tiles 12x/sec; keeps ~3.5x/sec refresh + full speed on load.")
                            .weak()
                            .small(),
                    );

                    ui.horizontal(|ui| {
                        ui.label("Worker Thread Pool Size (vanilla hardcoded = 3):");
                        let wt_label = if self.cfg.worker_threads == 0 {
                            "Auto (6 on Steam Deck)".to_string()
                        } else if self.cfg.worker_threads == 3 {
                            "3 (Vanilla)".to_string()
                        } else {
                            format!("{} threads", self.cfg.worker_threads)
                        };
                        egui::ComboBox::from_id_salt("worker_threads")
                            .selected_text(wt_label)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.cfg.worker_threads, 0, "Auto (Recommended)");
                                ui.selectable_value(&mut self.cfg.worker_threads, 3, "3 (Vanilla)");
                                for n in [4u32, 5, 6, 7, 8, 10, 12] {
                                    ui.selectable_value(&mut self.cfg.worker_threads, n, format!("{n} threads"));
                                }
                            });
                    });
                });

                ui.add_space(8.0);

                // Steam Deck / Proton Launch Option Box
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Steam Deck / Proton Setup (One-Time Steam Launch Option)")
                            .strong(),
                    );
                    ui.horizontal(|ui| {
                        ui.monospace(PROTON_LAUNCH_OPT);
                        if ui.button("Copy").clicked() {
                            ctx.copy_text(PROTON_LAUNCH_OPT.to_string());
                            self.message = "Copied Steam Launch Option to clipboard!".into();
                            self.is_error = false;
                        }
                    });
                    ui.label(
                        egui::RichText::new("Paste into Steam -> Prison Architect -> Properties -> Launch Options. (Not needed on native Windows.)")
                            .weak()
                            .small(),
                    );
                });

                ui.add_space(10.0);

                // Action Buttons
                ui.horizontal(|ui| {
                    let apply_btn = egui::Button::new(
                        egui::RichText::new("  Install  ")
                            .strong()
                            .size(15.0),
                    )
                    .fill(egui::Color32::from_rgb(35, 125, 65));

                    if ui.add_enabled(self.status.exe_exists, apply_btn).clicked() {
                        match apply_patch(Path::new(&self.game_dir), &self.cfg) {
                            Ok(m) => {
                                self.message = m;
                                self.is_error = false;
                                self.refresh();
                            }
                            Err(e) => {
                                self.message = e;
                                self.is_error = true;
                            }
                        }
                    }

                    if ui.button("  Uninstall  ").clicked() {
                        match revert_patch(Path::new(&self.game_dir)) {
                            Ok(m) => {
                                self.message = m;
                                self.is_error = false;
                                self.refresh();
                            }
                            Err(e) => {
                                self.message = e;
                                self.is_error = true;
                            }
                        }
                    }

                    if ui.button(if self.show_log { "Hide Last Run Log" } else { "View Last Run Log" }).clicked() {
                        self.refresh();
                        self.show_log = !self.show_log;
                    }
                });

                if !self.message.is_empty() {
                    ui.add_space(6.0);
                    let col = if self.is_error {
                        egui::Color32::from_rgb(245, 110, 110)
                    } else {
                        egui::Color32::from_rgb(120, 235, 140)
                    };
                    ui.colored_label(col, &self.message);
                }

                if self.show_log {
                    ui.add_space(6.0);
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        let txt = if self.status.last_log.is_empty() {
                            "(No yester_perf.log yet — launch Prison Architect once after applying.)"
                        } else {
                            &self.status.last_log
                        };
                        ui.monospace(txt);
                    });
                }
            });
        });
    }
}

fn run_cli(args: &[String]) -> i32 {
    let mut cmd = "";
    let mut preset = "recommended";
    let mut skip_launcher_override: Option<bool> = None;
    let mut custom_dir: Option<PathBuf> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--status" => cmd = "status",
            "--apply" => cmd = "apply",
            "--revert" | "--uninstall" => cmd = "revert",
            "--skip-launcher" => skip_launcher_override = Some(true),
            "--no-skip-launcher" => skip_launcher_override = Some(false),
            "--preset" => {
                if i + 1 < args.len() {
                    i += 1;
                    preset = args[i].as_str();
                }
            }
            "--help" | "-h" => {
                println!("YestersOptimizedPrisonArchitect v3.4.1");
                println!("Compatible with Tyr's Prison Architect Community Patch (recommended before or after):");
                println!("  {TYRS_PATCH_URL}");
                println!("Recommended Workshop mods: {OZONE_FIXES_URL} and (optional) {OZONE_EXTRAS_URL}\n");
                println!("Usage:");
                println!("  YestersOptimizedPrisonArchitect                         (launch GUI)");
                println!("  YestersOptimizedPrisonArchitect --status [game_dir]");
                println!("  YestersOptimizedPrisonArchitect --apply [--preset recommended|heap-only] [--skip-launcher|--no-skip-launcher] [game_dir]");
                println!("  YestersOptimizedPrisonArchitect --revert [game_dir]");
                return 0;
            }
            other if !other.starts_with('-') => {
                custom_dir = Some(PathBuf::from(other));
            }
            _ => {}
        }
        i += 1;
    }

    let dir = custom_dir.unwrap_or_else(find_pa_dir);
    match cmd {
        "status" => {
            let st = inspect_dir(&dir);
            println!("Game Dir: {}", dir.display());
            println!("Prison Architect64.exe: {}", if st.exe_exists { "FOUND" } else { "NOT FOUND" });
            println!("Tyr's Community Patch:  {}", if st.tyrs_detected { "DETECTED (Compatible!)" } else { "Not detected" });
            println!("Yester's Patcher DLL:   {}", if st.dll_installed { "INSTALLED" } else { "Not installed" });
            println!("Skip Paradox Launcher:  {}", if st.skip_launcher_active { "ACTIVE" } else { "Off" });
            println!("Recommended bug fixes:  {TYRS_PATCH_URL}\n                        {OZONE_FIXES_URL}\n                        {OZONE_EXTRAS_URL} (optional)");
            if !st.last_log.is_empty() {
                println!("\n--- yester_perf.log ---\n{}", st.last_log);
            }
            0
        }
        "apply" => {
            let mut cfg = match preset {
                "recommended" => PatchConfig::recommended(),
                "heap" | "heap-only" => PatchConfig::heap_only(),
                other => {
                    eprintln!("Error: unknown preset \"{other}\" (use recommended or heap-only)");
                    return 2;
                }
            };
            if let Some(sl) = skip_launcher_override {
                cfg.skip_launcher = sl;
            }
            match apply_patch(&dir, &cfg) {
                Ok(m) => {
                    println!("{m}");
                    println!("Preset: {preset}");
                    println!("Steam Deck / Proton Launch Option:\n  {PROTON_LAUNCH_OPT}");
                    println!("Recommended together with this patch:\n  {TYRS_PATCH_URL}\n  {OZONE_FIXES_URL}\n  {OZONE_EXTRAS_URL} (optional)");
                    0
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    1
                }
            }
        }
        "revert" => match revert_patch(&dir) {
            Ok(m) => {
                println!("{m}");
                0
            }
            Err(e) => {
                eprintln!("Error: {e}");
                1
            }
        },
        _ => 2,
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 {
        let code = run_cli(&args);
        std::process::exit(code);
    }

    let initial_dir = find_pa_dir();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("YestersOptimizedPrisonArchitect v3.4.1")
            .with_inner_size([720.0, 680.0])
            .with_min_inner_size([600.0, 520.0]),
        ..Default::default()
    };

    eframe::run_native(
        "YestersOptimizedPrisonArchitect v3.4.1",
        options,
        Box::new(move |_cc| Ok(Box::new(PatcherApp::new(initial_dir)))),
    )
}
