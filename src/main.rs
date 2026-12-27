//! `effectcraft-helper-script`: EffectCraft's script helper.
//!
//! Started by EffectCraft with `--effectcraft-helper`, it offers one effect, whose button finds
//! scripts and `.ffx` presets and lists them (`search`), and it turns an `.ffx` into an
//! EffectCraft preset when EffectCraft applies one (effects, keyframes, text animators, masks,
//! shapes, layer styles). Nothing is loaded before it is used.
//!
//! `effectcraft-helper-script prepare <script.jsx> [out.jsx]` writes the AE-mode copy (default:
//! `<name> (AE mode).jsx` next to the script). Compiled code is decoded first: a `.jsxbin`
//! (its copy goes to `%TEMP%\ec-script-helper`) and `eval("@JSXBIN@…")` blobs. The host name comes from
//! `script_helper.json`, else `host-name.txt` next to this program, else `aftereffects`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use ec_script_helper::COPY_START;
use ec_script_helper::search::{self, Search};
use effectcraft_effects::plugin::{EffectPlugin, PluginManifest};
use effectcraft_helper_host::protocol::{HELPER_ARG, PresetTarget};
use effectcraft_helper_host::serve::{Provider, serve};

struct Scripts;

impl Provider for Scripts {
    fn name(&self) -> String {
        "Scripts".into()
    }
    fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").into()
    }
    /// A folder (or script) the user picks is searched from then on.
    fn loads(&self) -> Vec<String> {
        vec!["jsx".into(), "jsxbin".into()]
    }
    fn presets(&self) -> Vec<String> {
        vec!["ffx".into()]
    }
    fn preset_targets(&mut self, paths: &[String], _effects: &[&PluginManifest]) -> Vec<Vec<PresetTarget>> {
        search::targets(paths)
    }
    fn read_whole_preset(&mut self, path: &str, layer_size: [f64; 2]) -> Option<Result<serde_json::Value, String>> {
        Some(convert(Path::new(path), layer_size))
    }
    fn effects(&mut self) -> (Vec<Arc<dyn EffectPlugin>>, Vec<String>) {
        (vec![Arc::new(Search::new(|src, out| prepare(src, Some(out.to_path_buf())).map(|_| ())))], vec![])
    }
    fn load(&mut self, path: &str) -> Result<(Vec<Arc<dyn EffectPlugin>>, Vec<String>), String> {
        // A folder picked for another helper (plug-ins) holds nothing for this one; "" asks for late effects.
        if !path.is_empty() && search::holds_any(Path::new(path)) {
            search::remember(path)?;
        }
        Ok((vec![], vec![]))
    }
    fn wants_padding(&self, _effect: &dyn EffectPlugin) -> bool {
        false
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [a] if *a == HELPER_ARG => match serve(&mut Scripts) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        ["prepare", src, rest @ ..] => match prepare(Path::new(src), rest.first().map(PathBuf::from)) {
            Ok(msg) => {
                println!("{msg}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: effectcraft-helper-script prepare <script.jsx> [out.jsx]");
            ExitCode::from(2)
        }
    }
}

/// An After Effects preset as an EffectCraft one.
fn convert(path: &Path, size: [f64; 2]) -> Result<serde_json::Value, String> {
    std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display())).and_then(|b| ec_script_helper::ffx_preset::ecpreset(&b, size))
}

fn host_name() -> String {
    if let Some(n) = search::host_name() {
        return n;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| std::fs::read_to_string(exe.with_file_name("host-name.txt")).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "aftereffects".into())
}

fn prepare(src: &Path, out: Option<PathBuf>) -> Result<String, String> {
    let bytes = std::fs::read(src).map_err(|e| format!("can't read {}: {e}", src.display()))?;
    // Older scripts are in the Windows code page; Latin-1 reads their accents and ©.
    let text = String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().into_iter().map(char::from).collect());
    let compiled = text.trim_start_matches('\u{feff}').trim_start().starts_with("@JSXBIN@");
    let decoded = compiled || text.contains("@JSXBIN@");
    let text = if compiled {
        // Nested eval("@JSXBIN@...") blobs too, so their maths gets AE mode as well.
        ec_script_helper::jsxbin::decode(&text).and_then(|t| ec_script_helper::jsxbin::unwrap(&t))
    } else if text.contains("@JSXBIN@") {
        ec_script_helper::jsxbin::unwrap(&text)
    } else {
        Ok(text)
    }
    .map_err(|e| format!("can't decode {}: {e}", src.display()))?;
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let out = match out {
        Some(out) => out,
        // Decoded code goes to the temp folder, never next to the compiled script.
        None if decoded => {
            let dir = std::env::temp_dir().join("ec-script-helper");
            std::fs::create_dir_all(&dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
            dir.join(format!("{stem} (AE mode).jsx"))
        }
        None => src.with_file_name(format!("{stem} (AE mode).jsx")),
    };
    if out == src {
        return Err("the AE-mode copy would replace the script itself".into());
    }
    let (mut copy, stats) = ec_script_helper::ae_mode(&text, &host_name());
    if out.parent() != src.parent() {
        // The copy lives elsewhere: `$.fileName` answers the original, so the script finds its own files.
        let path = src.canonicalize().unwrap_or_else(|_| src.to_path_buf()).display().to_string();
        let path = path.trim_start_matches(r"\\?\").replace('\\', "/").replace('"', "\\\"");
        let folder = path.rsplit_once('/').map_or("", |p| p.0);
        copy = format!(
            "{COPY_START}{folder}\"\ntry {{ Object.defineProperty($, \"fileName\", {{ get: function () {{ return \"{path}\"; }}, configurable: true }}); }} catch (e) {{}}\n{copy}"
        );
    }
    std::fs::write(&out, copy).map_err(|e| format!("can't write {}: {e}", out.display()))?;
    for (line, why) in &stats.kept_at {
        eprintln!("kept as it was from line {line}: {why}");
    }
    Ok(format!("{} ({} pieces, {} kept as they were, {} bytes)", out.display(), stats.pieces, stats.kept, stats.kept_bytes))
}
