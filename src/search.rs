//! "Script and Preset Helper ▸ Search for Scripts and Presets": an effect whose button looks through the script and
//! preset folders. It never runs on its own, only when the user presses it.
//!
//! Scripts (`.jsx`, `.jsxbin`) get a ready-to-run copy in EffectCraft's own Scripts folder, so File ▸
//! Scripts and the Window menu show them and EffectCraft reads one only when it is run.
//! `scripts.json` in the state folder remembers them: only new or changed files are prepared again.
//! Presets (`.ffx`) go to EffectCraft's own preset list, listed under this effect; one is converted
//! when it is applied.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use effectcraft_effects::plugin::{EffectPlugin, ParamChange, PluginFrame, PluginManifest, PluginParam, PluginParamKind, PluginParams};
use effectcraft_helper_host::protocol::PresetTarget;
use serde_json::{Value, json};

pub const ID: &str = "scripthelper.search";
/// The button. `ec_`: EffectCraft shows it as the effect's main action (blue).
const BUTTON: &str = "ec_search";
const HINT: &str = "Finds After Effects scripts and .ffx presets and lists them: scripts in File > Scripts and the Window menu, presets under this effect in Effects & Presets. Click Search again after adding new ones.";
/// Folders deeper than this below a search folder are not looked at.
const MAX_DEPTH: usize = 8;
/// EffectCraft gives a button press 120 s; what is not ready by then is done by the next press.
const BUDGET: Duration = Duration::from_secs(90);
const PANELS: &str = "ScriptUI Panels";

/// A file in the helper's state folder (EffectCraft's settings folder).
fn state(name: &str) -> Option<PathBuf> {
    std::env::var_os("EFFECTCRAFT_HELPER_STATE_DIR").map(|d| PathBuf::from(d).join(name))
}

/// `script_helper.json`: `folders` (searched besides the standard ones) and `host_name`.
/// Not `script_settings.json`: EffectCraft keeps scripts' own saved settings in a file of that name.
/// `Null` without a state folder; an unreadable file is an error, so it is never written over.
fn settings() -> Result<Value, String> {
    let Some(f) = state("script_helper.json") else { return Ok(Value::Null) };
    match std::fs::read_to_string(&f) {
        Ok(t) => serde_json::from_str(&t).map_err(|e| format!("{}: {e}", f.display())),
        Err(_) => Ok(json!({ "folders": [], "host_name": "aftereffects" })),
    }
}

/// The application name scripts are told, when the settings name one.
pub fn host_name() -> Option<String> {
    settings().ok()?.get("host_name")?.as_str().map(str::to_string).filter(|s| !s.is_empty())
}

/// Write through a temporary file, so a stop halfway never leaves half a list.
fn save(name: &str, v: &impl serde::Serialize) -> Result<(), String> {
    let Some(f) = state(name) else { return Ok(()) };
    let tmp = f.with_extension(format!("{}.tmp", std::process::id()));
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &f)).map_err(|e| format!("{}: {e}", f.display()))
}

/// Search `path` too from now on.
pub fn remember(path: &str) -> Result<(), String> {
    let mut s = settings()?;
    let Some(o) = s.as_object_mut() else { return Ok(()) };
    let Some(list) = o.entry("folders").or_insert_with(|| json!([])).as_array_mut() else { return Err("script_helper.json: `folders` is not a list".into()) };
    if !list.iter().any(|f| f.as_str().is_some_and(|f| f.eq_ignore_ascii_case(path))) {
        list.push(path.into());
        save("script_helper.json", &s)?;
    }
    Ok(())
}

/// The folders After Effects keeps scripts and presets in, then the user's own.
/// Linux has no After Effects: only the user's own.
pub fn folders() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from).unwrap_or_default();
    let below = |dir: PathBuf, prefix: &str, tail: &[&str]| -> Vec<PathBuf> {
        let versions = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(prefix));
        versions.flat_map(|e| tail.iter().map(move |t| e.path().join(t))).collect()
    };
    let mut all = below(env("APPDATA").join("Adobe/After Effects"), "", &["Scripts"]);
    all.extend(below(env("USERPROFILE").join("Documents/Adobe"), "After Effects", &["User Presets"]));
    all.extend(below(env("ProgramFiles").join("Adobe"), "Adobe After Effects", &["Support Files/Scripts", "Support Files/Presets"]));
    if cfg!(target_os = "macos") {
        all.extend(below(env("HOME").join("Library/Preferences/Adobe/After Effects"), "", &["Scripts"]));
        all.extend(below(env("HOME").join("Documents/Adobe"), "After Effects", &["User Presets"]));
        all.extend(below("/Applications".into(), "Adobe After Effects", &["Scripts", "Presets"]));
    }
    let own = settings().ok().and_then(|s| s.get("folders")?.as_array().cloned()).unwrap_or_default();
    all.extend(own.iter().filter_map(Value::as_str).map(PathBuf::from));
    all.retain(|p| p.exists());
    all
}

/// Where vendors install besides After Effects' own folders, as the OFX helper searches.
fn roots() -> Vec<PathBuf> {
    ["ProgramFiles", "ProgramData"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect()
}

/// Folders below `roots`, outside `known`, that hold presets (`.ffx` files) or, with `scripts`, are
/// named like After Effects' script folders and hold scripts. A found one is not looked into further.
/// Any other `.jsx` belongs to something else: an extension panel, a plug-in's window, a web page.
fn elsewhere(roots: &[PathBuf], known: &[PathBuf], scripts: bool) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, known: &[PathBuf], scripts: bool, out: &mut Vec<PathBuf>) {
        if known.iter().any(|k| k == dir) {
            return;
        }
        let is = |d: &Path, n: &str| d.file_name().is_some_and(|f| f.eq_ignore_ascii_case(n));
        let list: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| Some((e.path(), e.file_type().ok()?))).collect();
        let holds = if scripts {
            (is(dir, "Scripts") || is(dir, PANELS)) && !files(dir, &["jsx", "jsxbin"]).is_empty()
        } else {
            list.iter().any(|(p, t)| t.is_file() && has_ext(p, &["ffx"]))
        };
        if holds {
            out.push(dir.to_path_buf());
        } else if depth > 0 {
            // Adobe's other applications have their own scripts, which only run there.
            let other_app = |d: &Path| scripts && is(dir, "Adobe") && !d.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Adobe After Effects"));
            for (d, _) in list.iter().filter(|(d, t)| t.is_dir() && !is(d, "WindowsApps") && !is(d, "CEP") && !other_app(d)) {
                walk(d, depth - 1, known, scripts, out);
            }
        }
    }
    let mut out = vec![];
    for r in roots {
        walk(r, MAX_DEPTH, known, scripts, &mut out);
    }
    out.sort();
    out
}

/// The files below `path` (or `path` itself) whose extension is one of `exts`, with the folders
/// between. Left out, as in After Effects' own menus: folders in `(…)`, those run at start-up and
/// quit, and the folders beside panels (their support files).
fn files(path: &Path, exts: &[&str]) -> Vec<(PathBuf, Vec<String>)> {
    fn walk(dir: &Path, between: &[String], depth: usize, exts: &[&str], out: &mut Vec<(PathBuf, Vec<String>)>) {
        let mut list: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().collect();
        list.sort_by_key(std::fs::DirEntry::file_name);
        for e in list {
            // `file_type` does not follow links, so link cycles cannot recurse forever.
            let Ok(t) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if t.is_file() && has_ext(&e.path(), exts) {
                out.push((e.path(), between.to_vec()));
            } else if t.is_dir() && depth > 1 && !name.starts_with('(') && !["Startup", "Shutdown"].contains(&name.as_str()) && !is_panels(dir) {
                walk(&e.path(), &[between, &[name]].concat(), depth - 1, exts, out);
            }
        }
    }
    let mut out = vec![];
    if path.is_file() && has_ext(path, exts) {
        out.push((path.to_path_buf(), vec![]));
    }
    walk(path, &[], MAX_DEPTH, exts, &mut out);
    out
}

/// Whether `path` is or holds a script or a preset.
pub fn holds_any(path: &Path) -> bool {
    !files(path, &["jsx", "jsxbin", "ffx"]).is_empty()
}

fn has_ext(p: &Path, exts: &[&str]) -> bool {
    p.extension().is_some_and(|x| exts.iter().any(|e| x.eq_ignore_ascii_case(e)))
}

fn is_panels(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n == PANELS)
}

/// What `scripts.json` knows about one script.
#[derive(serde::Serialize, serde::Deserialize, Clone, Default, PartialEq, Debug)]
pub struct Entry {
    /// The script's and this helper's date and size when it was prepared.
    stamp: String,
    /// The copy, below the Scripts folder.
    copy: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    error: String,
}

fn stamp(p: &Path) -> String {
    std::fs::metadata(p).map_or(String::new(), |m| {
        let t = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        format!("{t}|{}", m.len())
    })
}

/// Whether `file` is there and is not a copy this helper made ([`crate::COPY_START`]).
fn users_own(file: &Path) -> bool {
    use std::io::Read;
    let mut start = vec![];
    std::fs::File::open(file).is_ok_and(|f| f.take(crate::COPY_START.len() as u64).read_to_end(&mut start).is_err() || start != crate::COPY_START.as_bytes())
}

/// Where each script's copy goes: `[ScriptUI Panels/]folder - folder/name.jsx`, as the script lies in
/// its Scripts folder (EffectCraft shows one level of submenus); one in no folder: `After Effects/`.
/// A name `used` by something else gets a number.
fn plan(roots: &[PathBuf], used: &dyn Fn(&str) -> bool) -> Vec<(PathBuf, String)> {
    let (mut taken, mut out): (HashMap<String, u64>, Vec<_>) = (HashMap::new(), vec![]);
    let mut seen = HashSet::new();
    for (path, between) in roots.iter().flat_map(|r| files(r, &["jsx", "jsxbin"])) {
        if !seen.insert(path.clone()) {
            continue;
        }
        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let panel = if path.parent().is_some_and(is_panels) { "ScriptUI Panels/" } else { "" };
        let group: Vec<&str> = between.iter().map(String::as_str).filter(|b| *b != PANELS).collect();
        let group = if group.is_empty() { "After Effects".into() } else { group.join(" - ") };
        let base = format!("{panel}{group}/{stem}");
        let mut n = 1;
        loop {
            let copy = if n == 1 { format!("{base}.jsx") } else { format!("{base} {n}.jsx") };
            match taken.get(&copy.to_lowercase()) {
                None if used(&copy) => {
                    n += 1;
                    continue;
                }
                None => {
                    taken.insert(copy.to_lowercase(), size);
                    out.push((path, copy));
                }
                // The same script in another After Effects version's folder.
                Some(s) if *s == size => {}
                Some(_) => {
                    n += 1;
                    continue;
                }
            }
            break;
        }
    }
    out
}

/// Bring the copies in `dest` up to date with the scripts in `roots` → how many are left for later.
/// `known` holds what was prepared before and gets the new state.
fn sync(
    roots: &[PathBuf],
    dest: &Path,
    known: &mut BTreeMap<String, Entry>,
    until: Instant,
    prepare: &(dyn Fn(&Path, &Path) -> Result<(), String> + Sync),
) -> usize {
    let helper = std::env::current_exe().map(|e| stamp(&e)).unwrap_or_default();
    let old = std::mem::take(known);
    let mut todo = vec![];
    let ours: HashSet<&str> = old.values().map(|e| e.copy.as_str()).collect();
    for (path, copy) in plan(roots, &|c| !ours.contains(c) && users_own(&dest.join(c))) {
        let (key, stamp) = (path.to_string_lossy().into_owned(), format!("{}|{helper}", stamp(&path)));
        match old.get(&key) {
            Some(e) if e.stamp == stamp && e.copy == copy && (!e.error.is_empty() || dest.join(&copy).exists()) => {
                known.insert(key, e.clone());
            }
            _ => todo.push((path, key, Entry { stamp, copy, error: String::new() })),
        }
    }
    let (next, made) = (AtomicUsize::new(0), Mutex::new(vec![]));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from).min(todo.len()) {
            s.spawn(|| {
                while let Some((path, key, e)) = todo.get(next.fetch_add(1, Ordering::Relaxed)).filter(|_| Instant::now() < until) {
                    let out = dest.join(&e.copy);
                    let r = std::fs::create_dir_all(out.parent().unwrap_or(dest)).map_err(|e| e.to_string()).and_then(|()| prepare(path, &out));
                    let e = Entry { error: r.err().unwrap_or_default(), ..e.clone() };
                    made.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((key.clone(), e));
                }
            });
        }
    });
    let made = made.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
    let left = todo.len() - made.len();
    known.extend(made);
    // Copies of scripts that are gone, moved or failed: only files this list says it made.
    let current: HashSet<&str> = known.values().filter(|e| e.error.is_empty()).map(|e| e.copy.as_str()).chain(todo.iter().map(|t| t.2.copy.as_str())).collect();
    for e in old.values().filter(|e| e.error.is_empty() && !current.contains(e.copy.as_str())) {
        let _ = std::fs::remove_file(dest.join(&e.copy));
    }
    left
}

/// The presets in `paths` as EffectCraft's preset list shows them, under the search effect: the
/// folder, the name and the effects EffectCraft doesn't have. One that can't be read is left out.
pub fn targets(paths: &[String]) -> Vec<Vec<PresetTarget>> {
    let one = |p: &String| {
        let path = Path::new(p);
        let preset = std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| crate::ffx_preset::read(&b, [1920.0, 1080.0])).ok()?;
        let mut needs: Vec<&str> = preset
            .effects
            .iter()
            .filter(|g| !g.match_id.starts_with("Pseudo/") && effectcraft_effects::find(&g.match_id).is_none())
            .map(|g| g.name.as_str())
            .collect();
        needs.sort_unstable();
        needs.dedup();
        let name = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
        let needs = if needs.is_empty() { String::new() } else { format!(" (needs {})", needs.join(", ")) };
        let shown = format!("{} / {}{needs}", name(path.parent().and_then(Path::file_name)), name(path.file_stem()));
        Some(PresetTarget { effect: ID.into(), name: shown, pick: None })
    };
    paths.iter().map(|p| one(p).into_iter().collect()).collect()
}

/// Look through the folders → (what was found, the folders holding presets).
fn run(prepare: &(dyn Fn(&Path, &Path) -> Result<(), String> + Sync)) -> Result<(String, Vec<PathBuf>), String> {
    let known = folders();
    let with = |scripts: bool| [known.clone(), elsewhere(&roots(), &known, scripts)].concat();
    let presets: Vec<(PathBuf, usize)> = with(false).iter().map(|r| (r.clone(), files(r, &["ffx"]).len())).filter(|p| p.1 > 0).collect();
    let mut said = format!("{} preset file(s)", presets.iter().map(|p| p.1).sum::<usize>());
    if let Some(dest) = state("Scripts") {
        let mut known: BTreeMap<String, Entry> =
            state("scripts.json").and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let before: HashSet<String> = known.keys().cloned().collect();
        let left = sync(&with(true), &dest, &mut known, Instant::now() + BUDGET, prepare);
        save("scripts.json", &known)?;
        let bad = known.values().filter(|e| !e.error.is_empty()).count();
        let new = known.keys().filter(|k| !before.contains(*k)).count();
        said = format!("{} script(s), {new} new, and {said}", known.len() - bad);
        if bad > 0 {
            said += &format!("; {bad} script(s) could not be read (why: scripts.json)");
        }
        if left > 0 {
            said += &format!("; {left} script(s) left, press Search again");
        }
        save("script_helper.json", &settings()?)?;
    }
    Ok((format!("Found {said}."), presets.into_iter().map(|p| p.0).collect()))
}

pub struct Search {
    manifest: PluginManifest,
    /// Writes a script's ready-to-run copy.
    prepare: fn(&Path, &Path) -> Result<(), String>,
}

impl Search {
    pub fn new(prepare: fn(&Path, &Path) -> Result<(), String>) -> Search {
        let param = |id: &str, name: &str, kind| PluginParam { id: id.into(), name: name.into(), group: String::new(), kind };
        let manifest = PluginManifest {
            api: 2,
            id: ID.into(),
            name: "Search for Scripts and Presets".into(),
            category: "Script and Preset Helper".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            author: String::new(),
            description: HINT.into(),
            params: vec![param(BUTTON, "Search", PluginParamKind::Button), param("result", "Result", PluginParamKind::Text { default: HINT.into() })],
        };
        Search { manifest, prepare }
    }
}

impl EffectPlugin for Search {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }

    /// The picture is left as it is.
    fn render(&self, _frame: &mut PluginFrame, _params: &PluginParams, _time: f64) -> Result<(), String> {
        Ok(())
    }

    fn press(&self, id: &str, _params: &PluginParams, _time: f64, _layer_size: [f64; 2], _instance_key: u64) -> Result<Vec<ParamChange>, String> {
        if id != BUTTON {
            return Ok(vec![]);
        }
        let (said, presets) = run(&self.prepare)?;
        let text = |id: &str, t: String| ParamChange { id: id.into(), values: vec![], text: Some(t) };
        // EffectCraft lists the presets in these folders in the background.
        let presets: Vec<String> = presets.iter().map(|p| p.display().to_string()).collect();
        Ok(vec![text("result", said), text("ec.presetPaths", presets.join("\n"))])
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn vendor_folders_are_found_without_other_programs_scripts() {
        let root = std::env::temp_dir().join(format!("script-elsewhere-{}", std::process::id()));
        for f in [
            "Vendor/Tool/Scripts/Kit/Move.jsx",
            "Vendor/Plug/Looks/A.ffx",
            "Vendor/Plug/Looks/More/B.ffx",
            "Vendor/Plug/dialogs/about.jsx",
            "Adobe/Adobe Premiere Pro 2027/Scripts/x.jsx",
            "Adobe/Adobe After Effects 2027/Support Files/Scripts/own.jsx",
            "Common/CEP/Scripts/panel.jsx",
        ] {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), "1").unwrap();
        }
        let (roots, own) = ([root.clone()], [root.join("Adobe/Adobe After Effects 2027/Support Files/Scripts")]);
        assert_eq!(elsewhere(&roots, &own, true), [root.join("Vendor/Tool/Scripts")]);
        assert_eq!(elsewhere(&roots, &own, false), [root.join("Vendor/Plug/Looks")]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn scripts_are_copied_once_and_follow_their_file() {
        let root = std::env::temp_dir().join(format!("script-search-{}", std::process::id()));
        let put = |p: &str, t: &str| {
            std::fs::create_dir_all(root.join(p).parent().unwrap()).unwrap();
            std::fs::write(root.join(p), t).unwrap();
        };
        put("a/Top.jsx", "1");
        put("a/Kit/Deep/Move.jsxbin", "22");
        put("a/ScriptUI Panels/Panel.jsx", "3");
        put("a/ScriptUI Panels/lib/part.jsx", "4");
        put("a/(support)/part.jsx", "5");
        put("a/Startup/run.jsx", "6");
        // Another version's folder: the same script again, and a different one of the same name.
        put("b/Top.jsx", "1");
        put("b/ScriptUI Panels/Panel.jsx", "3333");
        let (roots, dest) = ([root.join("a"), root.join("b")], root.join("dest"));
        // A script of the user's own under the same name is never written over.
        put("dest/Kit - Deep/Move.jsx", "the user's");
        let made = AtomicUsize::new(0);
        let copy = |a: &Path, b: &Path| {
            made.fetch_add(1, Ordering::Relaxed);
            std::fs::read_to_string(a).and_then(|t| std::fs::write(b, format!("{}{t}", crate::COPY_START))).map_err(|e| e.to_string())
        };
        let mut known = BTreeMap::new();
        let far = Instant::now() + Duration::from_secs(60);
        let names = |known: &BTreeMap<String, Entry>| {
            let mut v: Vec<String> = known.values().map(|e| e.copy.clone()).collect();
            v.sort();
            v
        };
        assert_eq!(sync(&roots, &dest, &mut known, far, &copy), 0);
        let all = ["After Effects/Top.jsx", "Kit - Deep/Move 2.jsx", "ScriptUI Panels/After Effects/Panel 2.jsx", "ScriptUI Panels/After Effects/Panel.jsx"];
        assert_eq!(names(&known), all);
        assert!(all.iter().all(|f| dest.join(f).exists()));
        assert_eq!(made.load(Ordering::Relaxed), 4);
        // Nothing changed: nothing is prepared again.
        sync(&roots, &dest, &mut known, far, &copy);
        assert_eq!(made.load(Ordering::Relaxed), 4);
        // Out of time: the changed script stays for the next press, its old copy stays too.
        put("a/Kit/Deep/Move.jsxbin", "changed");
        assert_eq!(sync(&roots, &dest, &mut known, Instant::now(), &copy), 1);
        assert!(dest.join(all[1]).exists());
        assert_eq!(sync(&roots, &dest, &mut known, far, &copy), 0);
        assert_eq!(std::fs::read_to_string(dest.join(all[1])).unwrap(), format!("{}changed", crate::COPY_START));
        // A deleted script takes its copy with it; other files there are left alone.
        put("dest/After Effects/mine.jsx", "x");
        std::fs::remove_file(root.join("a/Top.jsx")).unwrap();
        std::fs::remove_file(root.join("b/Top.jsx")).unwrap();
        sync(&roots, &dest, &mut known, far, &copy);
        assert!(!dest.join(all[0]).exists() && dest.join("After Effects/mine.jsx").exists());
        assert_eq!(std::fs::read_to_string(dest.join("Kit - Deep/Move.jsx")).unwrap(), "the user's");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
