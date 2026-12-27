//! After Effects presets (`.ffx`) as EffectCraft presets ([`ecpreset`]).
//!
//! An `.ffx` is a RIFX container of form `FaFX`. Its `LIST besc` holds, per saved effect, a
//! `LIST tdsp` naming it (the path `ADBE Effect Parade` ▸ the effect's match name) and the same
//! `LIST sspc` a layer holds in an `.aep` (parameter definitions and values). Scripts write one to
//! add their controls (a pseudo effect) and apply it with `applyPreset`.
//!
//! The effects go through the `.aep` importer unchanged: a one-layer project is written by the
//! exporter, the preset's `sspc`s are put into that layer's Effect Parade and the file is imported.
//! Effects EffectCraft has arrive with their values; others (pseudo effects, third-party plug-ins)
//! arrive as placeholders holding their parameters, as in an imported project.
//! Saved transform properties, shape contents, text animators and options, masks, layer styles,
//! camera and light options and the Source Text (its document and expression) come with it too.

use std::collections::BTreeMap;
use std::sync::Arc;

use effectcraft_color::Label;
use effectcraft_keyframe::{Justify, Keyframe, TextDoc, Value};
use effectcraft_project::{Comp, GroupKind, ItemKind, LayerSource, LightKind, Node, ParamUi, Project, PropGroup, Property, Solid, build};
use effectcraft_time::{FrameRate, TICKS_PER_SECOND, Tick};

use effectcraft_aep::export::{ExportOptions, export};
use effectcraft_aep::import::{ImportOptions, import};
use effectcraft_aep::{Body, Chunk, TextValue, parse_text_dict};
use serde_json::json;

/// Transform, Camera Options and Light Options: match name in the file, EffectCraft property id.
const SPECS: [(&str, &str); 8] = [
    ("ADBE Anchor Point", "anchor"),
    ("ADBE Position", "position"),
    ("ADBE Scale", "scale"),
    ("ADBE Rotate Z", "rotation"),
    ("ADBE Opacity", "opacity"),
    ("ADBE Orientation", "orientation"),
    ("ADBE Rotate X", "rotationX"),
    ("ADBE Rotate Y", "rotationY"),
];
const CAMERA: [(&str, &str); 5] = [
    ("ADBE Camera Zoom", "zoom"),
    ("ADBE Camera Depth of Field", "dof"),
    ("ADBE Camera Focus Distance", "focusDistance"),
    ("ADBE Camera Aperture", "aperture"),
    ("ADBE Camera Blur Level", "blurLevel"),
];
const LIGHT: [(&str, &str); 10] = [
    ("ADBE Casts Shadows", "castsShadows"),
    ("ADBE Light Intensity", "intensity"),
    ("ADBE Light Color", "color"),
    ("ADBE Light Cone Angle", "coneAngle"),
    ("ADBE Light Cone Feather 2", "coneFeather"),
    ("ADBE Light Falloff Type", "falloff"),
    ("ADBE Light Falloff Start", "radius"),
    ("ADBE Light Falloff Distance", "falloffDistance"),
    ("ADBE Light Shadow Darkness", "shadowDarkness"),
    ("ADBE Light Shadow Diffusion", "shadowDiffusion"),
];
/// An effect's own opacity, for an EffectCraft that has it.
const EFFECT_OPACITY: &str = "effectOpacity";
const GROUP_END: &str = "ADBE Group End";
/// The user name of a property that has none.
const NO_NAME: &str = "-_0_/-";

/// `tdmn`: a match name, 40 bytes.
fn tdmn(name: &str) -> Chunk<'static> {
    let mut b: Vec<u8> = name.bytes().take(39).collect();
    b.resize(40, 0);
    Chunk::data(*b"tdmn", b)
}

fn tdmn_name(c: &Chunk<'_>) -> Option<String> {
    let Body::Data(b) = &c.body else { return None };
    Some(String::from_utf8_lossy(b.split(|x| *x == 0).next()?).into_owned())
}

fn is_tdmn(c: &Chunk<'_>, name: &str) -> bool {
    c.is(b"tdmn") && tdmn_name(c).as_deref() == Some(name)
}

/// `tdsn`: a user name.
fn tdsn(name: &str) -> Chunk<'static> {
    Chunk { id: *b"tdsn", body: Body::Chunks(vec![Chunk::data(*b"Utf8", name.as_bytes().to_vec())]), pad: None }
}

fn kids_mut<'a>(c: &'a mut Chunk<'static>) -> Result<&'a mut Vec<Chunk<'static>>, String> {
    match &mut c.body {
        Body::List { children, .. } | Body::Chunks(children) => Ok(children),
        _ => Err("expected a list chunk".into()),
    }
}

fn list_mut<'a>(c: &'a mut Chunk<'static>, list_type: &[u8; 4]) -> Result<&'a mut Chunk<'static>, String> {
    kids_mut(c)?.iter_mut().find(|k| k.is_list(list_type)).ok_or_else(|| "missing child list".into())
}

/// The preset as an EffectCraft preset (`.ecpreset` JSON). Its keys count from 0, as in a saved one.
/// `size`: the layer it goes on, for the settings the file does not hold.
pub fn ecpreset(bytes: &[u8], size: [f64; 2]) -> Result<serde_json::Value, String> {
    let p = read(bytes, size)?;
    let props: Vec<_> = p
        .properties
        .iter()
        .map(|(path, pr)| match &pr.expr {
            // After Effects sets the formula alone and leaves the layer its own value.
            Some(e) if pr.keys.is_empty() && path != "text/sourceText" => json!({"path": path, "expression": e}),
            _ => json!({"path": path, "value": pr.value, "keys": pr.keys, "expression": pr.expr}),
        })
        .collect();
    let mut doc = json!({ "effectcraftAnimationPreset": 4, "effects": p.effects, "properties": props, "shapes": p.shapes, "textAnimators": p.animators, "masks": p.masks, "styles": p.styles });
    let mut first = i64::MAX;
    each_key_time(&mut doc, &mut |t| first = first.min(*t));
    each_key_time(&mut doc, &mut |t| *t = t.saturating_sub(first));
    Ok(doc)
}

/// The installed After Effects' own list of control sets (`PresetEffects.xml`), empty without one.
fn control_sets() -> &'static str {
    static XML: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    XML.get_or_init(|| {
        let adobe = std::path::PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_default()).join("Adobe");
        let xml = std::fs::read_dir(adobe).ok().and_then(|d| d.flatten().find_map(|d| std::fs::read(d.path().join("Support Files/PresetEffects.xml")).ok()));
        String::from_utf8_lossy(&xml.unwrap_or_default()).into_owned()
    })
}

/// Every key time in a preset. After Effects puts a preset's first key at the current time; a file
/// holds the times of the project it was saved in.
fn each_key_time(v: &mut serde_json::Value, f: &mut impl FnMut(&mut i64)) {
    match v {
        serde_json::Value::Object(o) => {
            for (name, v) in o {
                if let (true, Some(keys)) = (name == "keys", v.as_array_mut()) {
                    for time in keys.iter_mut().filter_map(|k| k.get_mut("time")) {
                        if let Some(mut t) = time.as_i64() {
                            f(&mut t);
                            *time = json!(t);
                        }
                    }
                } else {
                    each_key_time(v, f);
                }
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(|v| each_key_time(v, f)),
        _ => {}
    }
}

/// Whether `bytes` are an effect preset (`RIFX` form `FaFX`).
pub fn is_ffx(bytes: &[u8]) -> bool {
    bytes.get(..4) == Some(b"RIFX") && bytes.get(8..12) == Some(b"FaFX")
}

/// The effects an `.ffx` holds, in file order.
///
/// # Errors
/// The bytes are not a readable preset, or it holds no effect.
/// What an After Effects preset sets: its effects, and the transform properties it holds
/// (`transform/<id>`) with their keyframes and expression.
pub struct Preset {
    pub effects: Vec<PropGroup>,
    pub properties: Vec<(String, Property)>,
    /// A shape layer's contents (groups, paths, fills...), for shape layers.
    pub shapes: Vec<PropGroup>,
    /// A text layer's animators, for text layers.
    pub animators: Vec<PropGroup>,
    /// The layer's masks (MoGlyph's Spline cloner brings one named SPLINE), in pixels: from the
    /// layer's centre on a layer with a source, from its origin on a text or shape layer.
    pub masks: Vec<PropGroup>,
    /// The layer styles it applies.
    pub styles: Vec<PropGroup>,
    /// Effects matched by name (`fx_names`), with the settings that found no place, or `-`.
    pub unmatched: Vec<(String, String)>,
    /// What EffectCraft's importer left out, as it reports it.
    pub skipped: Vec<String>,
}

pub fn read(bytes: &[u8], size: [f64; 2]) -> Result<Preset, String> {
    if !is_ffx(bytes) {
        return Err("not an After Effects preset (.ffx)".into());
    }
    // The container reader takes the project form only; the chunks are the same.
    let mut egg = bytes.to_vec();
    if let Some(form) = egg.get_mut(8..12) {
        form.copy_from_slice(b"Egg!");
    }
    plain_states(&mut egg);
    let file = effectcraft_aep::parse(&egg).map_err(|e| format!("unreadable preset: {e}"))?;
    let saved = saved_entries(&file.chunks);
    // An effect saved alone, or the whole Effects group (its effects inside, as in a project).
    let mut fx: Vec<(String, Chunk<'static>)> = Vec::new();
    for Saved { path: p, body: b, .. } in &saved {
        if p.first().map(String::as_str) != Some(PARADE) {
            continue;
        }
        match (p.get(1), &b.body) {
            (Some(name), _) if b.is_list(b"sspc") => fx.push((name.clone(), b.clone())),
            (None, Body::List { children, .. }) if b.is_list(b"tdgp") => {
                for w in children.windows(2) {
                    if let [name, body] = w
                        && let Some(name) = tdmn_name(name).filter(|n| n != GROUP_END)
                        && body.is_list(b"sspc")
                    {
                        let mut sspc = body.clone();
                        title_as_in_aep(&mut sspc);
                        fx.push((name, sspc));
                    }
                }
            }
            _ => {}
        }
    }
    let first_alone = fx.len();
    let mut alone = vec![];
    for (m, sspc, saved) in settings_alone(&saved) {
        alone.push((m.clone(), saved));
        fx.push((m, sspc));
    }
    let built_in: Vec<_> = fx.iter().map(|(_, sspc)| BuiltIn::of(sspc)).collect();
    let mut units = vec![];
    let mut labels = vec![];
    for (_, sspc) in &mut fx {
        unit_sliders(sspc, &mut units);
        labels_as_in_aep(sspc);
        checkbox_labels(sspc, &mut labels);
    }
    let (camera, light) = (held(&saved, CAMERA_OPTIONS), held(&saved, LIGHT_OPTIONS));
    let two_node = !camera.is_empty() || !light.is_empty();
    // shortcut: a whole Transform group's Anchor Point is a fraction of a source the preset does not know, so only cameras and lights (pixels) take it; scale it to the target layer if a preset needs it.
    let tf: Vec<(&str, &Chunk<'static>)> = held(&saved, TRANSFORM)
        .into_iter()
        .filter(|(name, b, whole)| b.is_list(b"tdbs") && (!whole || two_node || name != "ADBE Anchor Point"))
        .filter_map(|(name, b, _)| SPECS.iter().find(|(m, _)| *m == name).map(|(m, _)| (*m, b)))
        .collect();
    // Shape contents: the whole Contents group, or each item saved on its own (as Joysticks 'n Sliders does).
    let shapes = saved_group(&saved, &[VECTORS]);
    // Text animators: the whole Animators group, or each animator saved on its own (as MoGlyph's presets do).
    let animators = saved_group(&saved, &[TEXT, ANIMATORS]);
    let masks = saved_group(&saved, &[MASKS]);
    // The Source Text: a `LIST btds` (its `tdbs` with the expression, its `btdk` document), as in a project.
    let document = saved.iter().find(|s| s.is(&[TEXT, DOCUMENT]) && s.body.is_list(b"btds")).map(|s| &s.body);
    // Text options, and animators older presets hold property by property.
    let text: Vec<&Saved> = saved
        .iter()
        .filter(|s| matches!(&s.path[..], [group, name, rest @ ..] if group == TEXT && name != DOCUMENT && (name != ANIMATORS || (animators.is_none() && rest.len() > 1))))
        .collect();
    let styles: Vec<&Saved> = saved.iter().filter(|s| s.top() == Some(STYLES)).collect();
    if fx.is_empty()
        && tf.is_empty()
        && shapes.is_none()
        && animators.is_none()
        && masks.is_none()
        && document.is_none()
        && text.is_empty()
        && styles.is_empty()
        && !two_node
    {
        return Err("the preset holds no effect or transform property".into());
    }
    let mut host = Project::default();
    let side = |v: f64| if v.is_finite() { v.round().clamp(1.0, 30000.0) as u32 } else { 100 };
    // Effect points are fractions of this; After Effects keeps the pixels on a layer of any size.
    let [w, h] = saved_size(bytes).unwrap_or(size).map(side);
    let comp = Comp::new(w, h, FrameRate::new(30, 1), Tick(TICKS_PER_SECOND));
    let cid = host.add_item("Preset", Label::None, None, ItemKind::Comp(Arc::new(comp)));
    let mut c = host.comp(cid).cloned().ok_or("no host composition")?;
    let source = if !camera.is_empty() {
        LayerSource::Camera
    } else if !light.is_empty() {
        LayerSource::Light { kind: LightKind::Spot }
    } else if animators.is_some() || document.is_some() || !text.is_empty() || !styles.is_empty() {
        LayerSource::Text
    } else if shapes.is_some() {
        LayerSource::Shape
    } else if masks.is_some() {
        // A null holds no masks, and a text layer's are in pixels, as a preset's.
        LayerSource::Text
    } else {
        // Not a null: its 100 x 100 would scale the effects' points.
        let solid = Solid { color: [0.5; 3], width: w, height: h, pixel_aspect: 1.0 };
        LayerSource::Solid { item: host.add_item("Preset", Label::None, None, ItemKind::Solid(solid)) }
    };
    let mut layer = build::layer(&mut host, &c, "Preset", source, (w, h), None);
    layer.switches.three_d |= tf.iter().any(|(m, _)| matches!(*m, "ADBE Rotate X" | "ADBE Rotate Y" | "ADBE Orientation"));
    c.layers.push(layer);
    if let Some(i) = host.item_mut(cid) {
        i.kind = ItemKind::Comp(Arc::new(c));
    }
    let aep = export(&host, &ExportOptions { allow_losses: true }).map_err(|e| e.to_string())?.bytes;
    let mut out = effectcraft_aep::parse(&aep).map_err(|e| e.to_string())?.into_owned();
    let layr = find_list(&mut out.chunks, b"Layr").ok_or("no layer in the host project")?;
    // A preset's layer settings hold the id of the layer it was saved from: here, the host's.
    let own = kids_mut(layr).map_err(|e| e.to_string())?.iter().find_map(|c| match &c.body {
        Body::Data(raw) if c.id == *b"ldta" => raw.get(..4).map(<[u8]>::to_vec),
        _ => None,
    });
    if let Some(own) = own {
        fx.iter_mut().for_each(|(_, sspc)| own_layer(sspc, &own));
    }
    let root = list_mut(layr, b"tdgp").map_err(|e| e.to_string())?;
    let kids = kids_mut(root).map_err(|e| e.to_string())?;
    if let Some(tdgp) = &shapes {
        let i = kids.iter().position(|c| is_tdmn(c, VECTORS)).ok_or("host shape layer without contents")?;
        let slot = kids.get_mut(i + 1).ok_or("host shape layer without contents")?;
        *slot = tdgp.clone();
    }
    if let Some(btds) = document {
        let i = kids.iter().position(|c| is_tdmn(c, TEXT)).ok_or("host text layer without text properties")?;
        let text = kids_mut(kids.get_mut(i + 1).ok_or("host text layer without text properties")?).map_err(|e| e.to_string())?;
        let j = text.iter().position(|c| is_tdmn(c, DOCUMENT)).ok_or("host text layer without a text document")?;
        *text.get_mut(j + 1).ok_or("host text layer without a text document")? = btds.clone();
    }
    if let Some(tdgp) = &animators {
        // Into the host's Text Properties: in place of its (empty) Animators, else before its end.
        let i = kids.iter().position(|c| is_tdmn(c, TEXT)).ok_or("host text layer without text properties")?;
        let text = kids_mut(kids.get_mut(i + 1).ok_or("host text layer without text properties")?).map_err(|e| e.to_string())?;
        match text.iter().position(|c| is_tdmn(c, ANIMATORS)).and_then(|j| text.get_mut(j + 1)) {
            Some(slot) => *slot = tdgp.clone(),
            None => {
                let end = text.iter().position(|c| is_tdmn(c, GROUP_END)).unwrap_or(text.len());
                text.splice(end..end, [tdmn(ANIMATORS), tdgp.clone()]);
            }
        }
    }
    for s in text.iter().chain(&styles).copied().chain(saved.iter().filter(|s| matches!(s.top(), Some(CAMERA_OPTIONS | LIGHT_OPTIONS)))) {
        put(kids, &s.path, &s.at, s);
    }
    let at = kids.iter().position(|c| is_tdmn(c, TRANSFORM)).ok_or("host layer without Transform")?;
    // A saved transform property replaces the host's: the value, keys and expression come with it.
    if let Some(group) = kids.get_mut(at + 1) {
        let props = kids_mut(group).map_err(|e| e.to_string())?;
        for (name, tdbs) in &tf {
            match props.iter().position(|c| is_tdmn(c, name)) {
                Some(i) => {
                    if let Some(slot) = props.get_mut(i + 1).filter(|c| c.is_list(b"tdbs")) {
                        *slot = (*tdbs).clone();
                    }
                }
                // The host leaves out properties at their default: the preset's goes before the group's end.
                None => {
                    let end = props.iter().position(|c| is_tdmn(c, GROUP_END)).unwrap_or(props.len());
                    props.splice(end..end, [tdmn(name), (*tdbs).clone()]);
                }
            }
        }
    }
    if !fx.is_empty() {
        let mut parade = vec![Chunk::data(*b"tdsb", vec![0, 0, 0, 1]), tdsn(NO_NAME)];
        for (name, sspc) in fx {
            parade.push(tdmn(&name));
            parade.push(sspc);
        }
        parade.push(tdmn(GROUP_END));
        kids.splice(at..at, [tdmn(PARADE), Chunk::list(*b"tdgp", parade)]);
    }
    if let Some(tdgp) = masks.clone() {
        // Masks come before the effects, as in a layer of a project.
        let at = kids.iter().position(|c| is_tdmn(c, PARADE) || is_tdmn(c, TRANSFORM)).ok_or("host layer without Transform")?;
        kids.splice(at..at, [tdmn(MASKS), tdgp]);
    }
    let aep = effectcraft_aep::write(&out).map_err(|e| e.to_string())?;

    let mut project = Project::default();
    let mut options = ImportOptions::new(&|_| false);
    options.allow_losses = true;
    let imported = import(&mut project, &aep, &options).map_err(|e| e.to_string())?;
    let comp = imported.comps.first().and_then(|id| project.comp(*id)).ok_or("the preset imported no composition")?;
    let layer = comp.layers.first().ok_or("the preset imported no layer")?;
    let mut unmatched = vec![];
    let mut effects: Vec<PropGroup> = layer
        .props
        .group("effects")
        .map(|fx| {
            fx.children
                .iter()
                .filter_map(|n| match n {
                    Node::Group(g) => Some(g.clone()),
                    Node::Prop(_) => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let mut skipped: Vec<String> = imported.report.losses.iter().flat_map(|l| l.details.iter().cloned()).collect();
    let (palettes, formulas) = in_effects(&aep, &mut effects, &mut skipped);
    let mut palettes = palettes.into_iter();
    let mut replaced = vec![];
    for g in &mut effects {
        let GroupKind::Effect { effect } = &g.kind else { continue };
        if effect.starts_with("Pseudo/") || effectcraft_effects::find(effect).is_some() {
            continue;
        }
        let m = effect.clone();
        for p in g.children.iter_mut() {
            if let Node::Prop(p) = p
                && p.name.is_empty()
                && let Some((_, label)) = labels.iter().find(|(id, _)| *id == p.match_id)
            {
                p.name.clone_from(label);
            }
        }
        let palette = if m == COLORAMA { palettes.next().flatten() } else { None };
        match crate::fx_names::by_name(g, &m, size, &units) {
            Some((mut made, lost)) => {
                if let Some(stops) = palette {
                    let mut p = vec![];
                    crate::fx_names::props(&mut made, &mut p);
                    for p in p {
                        match (p.name.as_str(), &p.ui) {
                            ("Output Cycle", _) => p.value = Value::Str(stops.clone()),
                            ("Use Preset Palette", ParamUi::Popup { options }) => {
                                p.value = Value::Enum(options.iter().position(|o| o == "Custom").and_then(|i| u32::try_from(i).ok()).unwrap_or(0))
                            }
                            _ => {}
                        }
                    }
                }
                unmatched.push((m.clone(), format!("{} without {lost:?}", made.match_id)));
                replaced.push((m, std::mem::replace(g, made)));
            }
            // Only sliders and boxes the preset's expressions read: a control set, nothing to draw.
            None if control_sets().contains(&format!("matchname=\"{m}\"")) => g.kind = GroupKind::Effect { effect: format!("Pseudo/{m}") },
            None => unmatched.push((m, "-".into())),
        }
    }
    for (g, (m, kept)) in effects.iter_mut().skip(first_alone).zip(&alone) {
        crate::fx_names::defaults(g, m, kept);
    }
    // A mask that limits an effect does not cut the layer.
    let limits: Vec<usize> = built_in.iter().flat_map(|b| b.limits.clone()).collect();
    if built_in.len() == effects.len() {
        effects.iter_mut().zip(built_in).for_each(|(g, b)| b.put(g));
    }
    for g in &mut effects {
        // The importer leaves these unset for the layer itself, which here reads what the effects above made of it.
        let unset = matches!(&g.kind, GroupKind::Effect { effect } if ["ec.blur.compound", "ec.distort.displacementmap", "ec.channel.setmatte"].contains(&effect.as_str()));
        let mut p = vec![];
        crate::fx_names::props(g, &mut p);
        // A point with a formula is a fraction of the layer the preset lands on; the others keep the saved layer's pixels.
        if let Some([w, h]) = saved_size(bytes) {
            let [tw, th] = size.map(side).map(f64::from);
            for p in p.iter_mut().filter(|p| p.ui == ParamUi::Point && p.has_expression()) {
                let scale = |v: &mut Value| {
                    if let Value::Vec2([x, y]) = v {
                        (*x, *y) = (*x * tw / w, *y * th / h);
                    }
                };
                scale(&mut p.value);
                for k in &mut p.keys {
                    scale(&mut k.value);
                    for t in [&mut k.spatial_in, &mut k.spatial_out] {
                        (t[0], t[1]) = (t[0] * tw / w, t[1] * th / h);
                    }
                }
            }
        }
        let own: Vec<String> = p
            .iter_mut()
            .filter(|p| p.value == Value::Layer(Some(layer.id.0)) || unset && p.value == Value::Layer(None))
            .map(|p| (p.value = Value::Layer(Some(OWN_LAYER)), p.match_id.clone()).1)
            .collect();
        // It reads the layer's own picture, before its effects.
        for p in p.iter_mut().filter(|p| p.ui == ParamUi::Hidden && own.iter().any(|id| effectcraft_effects::layer_source_id(id) == p.match_id)) {
            p.value = Value::Enum(0);
        }
    }
    let mut properties: Vec<(String, Property)> = tf
        .iter()
        .filter_map(|(m, _)| SPECS.iter().find(|(n, _)| n == m))
        .filter_map(|(_, id)| {
            // A camera's or light's Anchor Point is its point of interest.
            let path = format!("transform/{}", if two_node && *id == "anchor" { "poi" } else { id });
            layer.props.prop(&path).map(|p| (path, p.clone()))
        })
        .collect();
    // Position counts the pixels of the composition it was saved in (old video: 0.9 wide).
    // shortcut: for a target with square pixels; divide by its pixel aspect once the caller passes it.
    let aspect = pixel_aspect(bytes);
    if let Some((_, p)) = properties.iter_mut().find(|(path, _)| path == "transform/position").filter(|_| aspect != 1.0) {
        let narrow = |v: &mut Value| match v {
            Value::Vec2([x, _]) | Value::Vec3([x, ..]) => *x *= aspect,
            _ => {}
        };
        narrow(&mut p.value);
        for k in &mut p.keys {
            narrow(&mut k.value);
            for t in [&mut k.spatial_in, &mut k.spatial_out] {
                t[0] *= aspect;
            }
        }
    }
    for (list, table, group) in [(&camera, &CAMERA[..], "cameraOptions"), (&light, &LIGHT[..], "lightOptions")] {
        for (name, ..) in list {
            let Some((_, id)) = table.iter().find(|(m, _)| m == name) else { continue };
            let path = format!("{group}/{id}");
            if let Some(p) = layer.props.prop(&path) {
                properties.push((path, p.clone()));
            }
        }
    }
    // shortcut: text options at their default are left out, so a preset does not reset one the layer already changed; compare with the saved names if one must.
    let mut next = 0;
    let mut ids = build::Ids(&mut next);
    for (group, default) in [("moreOptions", build::more_options(&mut ids)), ("pathOptions", build::path_options(&mut ids))] {
        for d in default.props() {
            let path = format!("text/{group}/{}", d.match_id);
            if let Some(p) = layer.props.prop(&path).filter(|p| !text.is_empty() && (p.value != d.value || !p.keys.is_empty() || p.expr.is_some())) {
                properties.push((path, p.clone()));
            }
        }
    }
    if let Some(p) = layer.props.prop("text/perChar3d").filter(|p| p.value == Value::Bool(true)) {
        properties.push(("text/perChar3d".into(), p.clone()));
    }
    // The text's Path is a mask, stored by its number (`tdli`, from 0).
    // shortcut: it counts the preset's own masks; offset it by the layer's if a preset is applied to a masked text layer.
    if masks.is_some()
        && let Some(n) = saved.iter().find(|s| s.is(&[TEXT, PATH_OPTIONS])).and_then(|s| mask_number(&s.body))
        && let Some(p) = layer.props.prop("text/pathOptions/path")
    {
        let mut p = p.clone();
        p.value = Value::Enum(n.saturating_add(1));
        properties.push(("text/pathOptions/path".into(), p));
    }
    if let Some(btds) = document
        && let Some(st) = layer.props.prop("text/sourceText")
    {
        let mut st = st.clone();
        if let Value::Text(first) = &st.value
            && let Some((value, keys)) = texts(btds, first)
        {
            (st.value, st.keys) = (value, keys);
        }
        properties.push(("text/sourceText".into(), st));
    }
    let groups = |g: Option<&PropGroup>| -> Vec<PropGroup> {
        g.map(|g| g.children.iter().filter_map(|n| if let Node::Group(g) = n { Some(g.clone()) } else { None }).collect()).unwrap_or_default()
    };
    let mut shapes = groups(layer.props.group("contents"));
    let mut animators = groups(layer.props.group("text").and_then(|t| t.sub("animators")));
    let mut masks = groups(layer.props.group("masks"));
    for n in limits {
        if let Some(GroupKind::Mask { mode, .. }) = masks.get_mut(n - 1).map(|m| &mut m.kind) {
            *mode = effectcraft_project::MaskMode::None;
        }
    }
    let mut styles = groups(layer.layer_styles()).into_iter().filter(|g| effectcraft_project::styles::style_id(&g.match_id).is_some()).collect::<Vec<_>>();
    // The importer keeps its own gradient; the preset's is XML text.
    for s in saved.iter().filter(|s| s.top() == Some(STYLES)) {
        let Some(g) = gradient(&s.body) else { continue };
        let Some((style, _)) = s.path.get(1).and_then(|n| n.split_once('/')) else { continue };
        let Some(map) = effectcraft_aep::style_map::by_ae(style) else { continue };
        let Some(id) = map.params.iter().find(|p| p.ae == "gradient").map(|p| p.ec) else { continue };
        if let Some(p) = styles.iter_mut().filter(|t| t.match_id == map.ec).find_map(|t| t.prop_mut(id)) {
            p.value = Value::Gradient(g);
            skipped.retain(|l| !(l.contains(style) && l.contains("gradient colours")));
        }
    }
    // `effect("Fractal Noise")(13)`: the number counts a twirl-down's start and end too.
    let named = effects.clone();
    let in_groups = effects.iter_mut().chain(&mut shapes).chain(&mut animators).chain(&mut masks).flat_map(|g| {
        let mut p = vec![];
        crate::fx_names::props(g, &mut p);
        p
    });
    for e in in_groups.chain(properties.iter_mut().map(|(_, p)| p)).filter_map(|p| p.expr.as_mut()) {
        let text = replaced.iter().fold(e.text.clone(), |t, (m, g)| crate::fx_names::match_names_to_names(m, g, &t));
        e.text = with_semicolon(crate::fx_names::numbers_to_names(&named, &text));
    }
    for (i, id, factor) in formulas {
        if let Some(e) = effects.get_mut(i).and_then(|g| g.prop_mut(&id)).and_then(|p| p.expr.as_mut()) {
            e.text = in_units(&e.text, factor);
        }
    }
    if effects.is_empty() && properties.is_empty() && shapes.is_empty() && animators.is_empty() && masks.is_empty() && styles.is_empty() {
        let why = imported.report.losses.iter().flat_map(|l| &l.details).next().map(|d| format!(": {d}")).unwrap_or_default();
        return Err(format!("the preset imported no effect, transform property, shape, text animator or mask{why}"));
    }
    Ok(Preset { effects, properties, shapes, animators, masks, styles, unmatched, skipped })
}

/// The layer a preset is applied to, as a layer setting's value; EffectCraft puts its id there.
const OWN_LAYER: u64 = u64::MAX;

/// The pixel aspect ratio of the composition a preset was saved in (`beso`: four numbers, the
/// layer's and the composition's size, then their pixel aspects).
fn pixel_aspect(bytes: &[u8]) -> f64 {
    saved_f64(bytes, 48).filter(|a| (0.1..=10.0).contains(a)).unwrap_or(1.0)
}

/// The number at `at` bytes after `beso`.
fn saved_f64(bytes: &[u8], at: usize) -> Option<f64> {
    let i = bytes.windows(4).position(|w| w == b"beso")? + at;
    Some(f64::from_be_bytes(bytes.get(i..i + 8)?.try_into().ok()?))
}

/// The size, in square pixels, of the layer a preset was saved from; of its composition for a text
/// or shape layer (whose own is stored as 1 x 1).
fn saved_size(bytes: &[u8]) -> Option<[f64; 2]> {
    let i = bytes.windows(4).position(|w| w == b"beso")?;
    let side = |at: usize| Some(f64::from(u16::from_be_bytes(bytes.get(i + at..i + at + 2)?.try_into().ok()?)));
    let (size, aspect) = match [side(32)?, side(34)?] {
        [w, h] if w > 1.0 && h > 1.0 => ([w, h], saved_f64(bytes, 40)?),
        _ => ([side(36)?, side(38)?], saved_f64(bytes, 48)?),
    };
    (size[0] > 1.0 && size[1] > 1.0 && (0.1..=10.0).contains(&aspect)).then_some([size[0] * aspect, size[1]])
}

/// A property's state (`tdsb`) is 1 when written, 3 at its default; a preset can hold more marks in
/// the higher bits (0x201, 0x2001), which the importer takes for "not written" and drops the value.
fn plain_states(raw: &mut [u8]) {
    const HEAD: &[u8] = b"tdbstdsb\0\0\0\x04";
    let at: Vec<usize> = raw.windows(HEAD.len()).enumerate().filter(|(_, w)| *w == HEAD).map(|(i, _)| i + HEAD.len()).collect();
    for i in at {
        if let Some([a, b, c, d]) = raw.get_mut(i..i + 4) {
            (*a, *b, *c, *d) = (0, 0, 0, *d & 3);
        }
    }
}

/// The labels and popup items of an effect's settings (`pdnm`) in the `.aep` form: presets from
/// before CC store them as plain bytes, which the importer takes for no names.
fn labels_as_in_aep(c: &mut Chunk<'static>) {
    match &mut c.body {
        Body::List { children, .. } | Body::Chunks(children) => children.iter_mut().for_each(labels_as_in_aep),
        Body::Data(raw) if c.id == *b"pdnm" && !raw.starts_with(b"Utf8") => {
            let text = raw.split(|b| *b == 0).next().unwrap_or_default().to_vec();
            *c = Chunk { id: *b"pdnm", body: Body::Chunks(vec![Chunk::data(*b"Utf8", text)]), pad: None };
        }
        _ => {}
    }
}

const COLORAMA: &str = "APC Colorama";

/// What the importer leaves out of the effects in `aep` (one layer, `effects` in the same order):
/// Colorama's colour cycles, one per Colorama as EffectCraft writes them, and the formulas on
/// settings it measures differently. Those are put on the settings; returned with the effect's
/// number, the setting and the factor its result needs.
fn in_effects(aep: &[u8], effects: &mut [PropGroup], skipped: &mut Vec<String>) -> (Vec<Option<String>>, Vec<(usize, String, f64)>) {
    let (mut palettes, mut formulas) = (vec![], vec![]);
    let Ok(file) = effectcraft_aep::parse(aep) else { return (palettes, formulas) };
    let Some(view) = effectcraft_aep::Project::new(&file) else { return (palettes, formulas) };
    let defs = view.effect_definition_index();
    let items = view.all_items();
    let comps: Vec<_> = items.iter().filter_map(|i| i.comp()).collect();
    let layers: Vec<_> = comps.iter().flat_map(|c| c.layers()).collect();
    let fx: Vec<_> = layers.iter().flat_map(|l| l.effects()).collect();
    palettes.extend(fx.iter().filter(|f| f.match_name() == COLORAMA).map(|f| f.arbitrary_data("APC Colorama-0012").and_then(cycle)));
    if fx.len() != effects.len() {
        return (palettes, formulas);
    }
    for (i, (f, g)) in fx.iter().zip(effects).enumerate() {
        if !matches!(&g.kind, GroupKind::Effect { effect } if effectcraft_effects::find(&effect[..]).is_some()) {
            continue;
        }
        let mut to = vec![];
        crate::fx_names::props(g, &mut to);
        for p in defs.params(f) {
            let Some((text, enabled)) = p.stored().and_then(|s| Some((s.expression()?, s.expression_enabled()?))) else { continue };
            let Some(max) = p.valid_max().filter(|m| *m > 0.0) else { continue };
            let Some(t) = to.iter_mut().find(|t| t.name == p.name && t.expr.is_none() && matches!(t.value, Value::Scalar(_))) else { continue };
            let full = match t.ui {
                ParamUi::Percent => 100.0,
                ParamUi::Slider { max, .. } => max,
                _ => continue,
            };
            t.expr = Some(effectcraft_project::Expression { text, enabled });
            formulas.push((i, t.match_id.clone(), full / max));
            skipped.retain(|l| !(l.contains(&p.match_name) && l.contains("the expression on parameter")));
        }
    }
    (palettes, formulas)
}

/// A formula written for After Effects' units, on a setting that is `factor` times as large here.
fn in_units(text: &str, factor: f64) -> String {
    let quoted = if text.contains(['`', '\\']) || text.contains("${") { serde_json::Value::from(text).to_string() } else { format!("`{text}`") };
    format!(
        "(function (value, wiggle) {{ return eval({quoted}); }})(value / {factor}, (function (w, v) {{ return function () {{ return w.apply(null, arguments) - v + v / {factor}; }}; }})(wiggle, value)) * {factor}"
    )
}

/// A Colorama colour cycle: 64 places of eight bytes (position of 65536, alpha, red, green, blue),
/// then how many are used. As EffectCraft writes it: `position:r,g,b,a ...`.
fn cycle(raw: &[u8]) -> Option<String> {
    let used = u32::from_be_bytes(raw.get(512..516)?.try_into().ok()?);
    let stops: Vec<String> = raw
        .chunks_exact(8)
        .take(usize::try_from(used).ok()?.min(64))
        .filter_map(|s| {
            let [p0, p1, p2, p3, a, r, g, b] = *s else { return None };
            let c = |v: u8| format!("{:.4}", f64::from(v) / 255.0);
            // The last place is the end of the circle, which would read as its start.
            let at = (f64::from(u32::from_be_bytes([p0, p1, p2, p3])) / 65536.0).min(0.99998);
            Some(format!("{at:.5}:{},{},{},{}", c(r), c(g), c(b), c(a)))
        })
        .collect();
    (!stops.is_empty()).then(|| stops.join(" "))
}

/// The gradient saved in `c` as XML: `Stops Color` holds position, middle, red, green, blue, 1;
/// `Stops Alpha` position, middle, opacity.
/// shortcut: the first of a keyed gradient, stops blended straight (every middle seen was 0.5); read the middles if a preset moves one.
fn gradient(c: &Chunk<'_>) -> Option<effectcraft_keyframe::Gradient> {
    let xml = match &c.body {
        Body::List { children, .. } | Body::Chunks(children) => return children.iter().find_map(gradient),
        Body::Data(raw) => std::str::from_utf8(raw).ok().filter(|t| t.contains("Gradient Color Data"))?,
        Body::OpaqueList { .. } => return None,
    };
    let stops = |key: &str| -> Vec<Vec<f64>> {
        xml.split(&format!("<key>{key}</key>"))
            .skip(1)
            .map(|s| s.split("</array>").next().unwrap_or_default().split("<float>").skip(1).filter_map(|n| n.split('<').next()?.trim().parse().ok()).collect())
            .collect()
    };
    #[allow(clippy::cast_possible_truncation)]
    let small = |v: f64| v as f32;
    let colors: Vec<_> = stops("Stops Color")
        .iter()
        .filter_map(|s| if let [at, _, r, g, b, ..] = s[..] { Some((at, [small(r), small(g), small(b), 1.0])) } else { None })
        .collect();
    let opacities: Vec<_> = stops("Stops Alpha").iter().filter_map(|s| if let [at, _, a, ..] = s[..] { Some((at, small(a))) } else { None }).collect();
    (!colors.is_empty() && !opacities.is_empty()).then_some(effectcraft_keyframe::Gradient { colors, opacities })
}

/// Points every layer setting in `c` that names a layer at `own` (an id as saved).
fn own_layer(c: &mut Chunk<'static>, own: &[u8]) {
    match &mut c.body {
        Body::List { children, .. } | Body::Chunks(children) => children.iter_mut().for_each(|c| own_layer(c, own)),
        Body::Data(raw) if c.id == *b"tdpi" && raw.iter().any(|b| *b != 0) => *c = Chunk::data(*b"tdpi", own.to_vec()),
        _ => {}
    }
}

const PARADE: &str = "ADBE Effect Parade";
const TRANSFORM: &str = "ADBE Transform Group";
const VECTORS: &str = "ADBE Root Vectors Group";
const TEXT: &str = "ADBE Text Properties";
const ANIMATORS: &str = "ADBE Text Animators";
const DOCUMENT: &str = "ADBE Text Document";
const MASKS: &str = "ADBE Mask Parade";
const PATH_OPTIONS: &str = "ADBE Text Path Options";
const STYLES: &str = "ADBE Layer Styles";
const CAMERA_OPTIONS: &str = "ADBE Camera Options Group";
const LIGHT_OPTIONS: &str = "ADBE Light Options Group";

/// One saved property or group.
struct Saved {
    /// Its match names from the layer down.
    path: Vec<String>,
    /// Per match name, its number among the siblings that share it (from 0).
    at: Vec<usize>,
    body: Chunk<'static>,
    /// A mask's mode and invert switch, stored before its body.
    mkif: Option<Chunk<'static>>,
}

impl Saved {
    fn is(&self, path: &[&str]) -> bool {
        self.path.iter().map(String::as_str).eq(path.iter().copied())
    }
    /// The top-level group it is in.
    fn top(&self) -> Option<&str> {
        self.path.first().map(String::as_str)
    }
}

/// The properties saved in the top-level `group`, one by one or with the whole group (true):
/// match name and body. Those a group stores without having set them are left out.
fn held<'s>(saved: &'s [Saved], group: &str) -> Vec<(String, &'s Chunk<'static>, bool)> {
    let mut out = Vec::new();
    for s in saved.iter().filter(|s| s.top() == Some(group)) {
        match (s.path.get(1), &s.body.body) {
            (Some(name), _) if s.path.len() == 2 => out.push((name.clone(), &s.body, false)),
            (None, Body::List { children, .. }) => {
                for w in children.windows(2) {
                    if let [name, body] = w
                        && let Some(name) = tdmn_name(name).filter(|n| n != GROUP_END)
                        && !unused(body)
                    {
                        out.push((name, body, true));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Puts a saved entry into the property tree `kids`, making the groups on its way.
fn put(kids: &mut Vec<Chunk<'static>>, path: &[String], at: &[usize], saved: &Saved) {
    let (Some(name), Some(n)) = (path.first(), at.first()) else { return };
    // Enough for any preset; a damaged number must not build millions of groups.
    let n = (*n).min(99);
    let slots = |kids: &[Chunk<'_>]| -> Vec<usize> { kids.iter().enumerate().filter(|(_, c)| is_tdmn(c, name)).map(|(i, _)| i).collect() };
    let end = |kids: &[Chunk<'_>]| kids.iter().position(|c| is_tdmn(c, GROUP_END)).unwrap_or(kids.len());
    if path.len() == 1 {
        let mut body = saved.body.clone();
        names_as_in_aep(&mut body);
        unused_dropped(&mut body);
        let mut new = vec![tdmn(name)];
        new.extend(saved.mkif.clone());
        new.push(body);
        let range = match slots(kids).get(n) {
            Some(i) => {
                let next = kids.iter().skip(i + 1).position(|c| c.is(b"tdmn")).map_or(kids.len(), |k| i + 1 + k);
                *i..next
            }
            None => end(kids)..end(kids),
        };
        kids.splice(range, new);
        return;
    }
    while slots(kids).len() <= n {
        let group = Chunk::list(*b"tdgp", vec![Chunk::data(*b"tdsb", vec![0, 0, 0, 1]), tdsn(NO_NAME), tdmn(GROUP_END)]);
        let i = end(kids);
        kids.splice(i..i, [tdmn(name), group]);
    }
    if let Some(i) = slots(kids).get(n)
        && let Some(Body::List { children, .. }) = kids.get_mut(i + 1).map(|c| &mut c.body)
    {
        put(children, path.get(1..).unwrap_or_default(), at.get(1..).unwrap_or_default(), saved);
    }
}

/// What every effect has beside its own settings, which the importer leaves out.
#[derive(Default)]
struct BuiltIn {
    /// Its mask settings (`tdli`), in order: the mask's number from 1, 0 for none.
    masks: Vec<f64>,
    /// The masks it is limited to (Compositing Options), from 1.
    limits: Vec<usize>,
    /// Effect Opacity, from 0 to 100, unless it is 100.
    opacity: Option<(f64, Option<String>)>,
}

impl BuiltIn {
    fn of(sspc: &Chunk<'_>) -> Self {
        let mut out = Self::default();
        out.read(sspc);
        out
    }

    fn read(&mut self, c: &Chunk<'_>) {
        let Body::List { children, .. } = &c.body else { return };
        for w in children.windows(2) {
            let [name, tdbs] = w else { continue };
            let (Some(name), Body::List { children: kids, .. }, true) = (tdmn_name(name), &tdbs.body, tdbs.is_list(b"tdbs")) else { continue };
            let data = |id: &[u8; 4]| kids.iter().find(|k| k.id == *id).and_then(Chunk::bytes);
            if let Some(n) = data(b"tdli").and_then(|b| b.get(..4)?.try_into().ok()) {
                let n = i32::from_be_bytes(n) + 1;
                self.masks.push(f64::from(n));
                if name == "ADBE Effect Path Stream Ref" {
                    self.limits.extend(usize::try_from(n).ok().filter(|n| *n > 0));
                }
            }
            if name == "ADBE Effect Mask Opacity" {
                // shortcut: keyframes on it are not read; no preset seen has any.
                let value = data(b"cdat").and_then(|b| b.get(..8)?.try_into().ok()).map_or(1.0, f64::from_be_bytes) * 100.0;
                let text = data(b"Utf8").map(|b| String::from_utf8_lossy(b).trim_end_matches('\0').to_string());
                self.opacity = Some((value, text)).filter(|(v, t)| *v < 100.0 || t.is_some());
            }
        }
        children.iter().for_each(|c| self.read(c));
    }

    fn put(self, g: &mut PropGroup) {
        let GroupKind::Effect { effect } = &g.kind else { return };
        if effect.starts_with("ec.control.") || effectcraft_effects::find(effect).is_none() {
            return;
        }
        if let Some((value, text)) = self.opacity {
            let mut p = Property::new(0, EFFECT_OPACITY, "Effect Opacity", Value::Scalar(value)).with_ui(ParamUi::Percent);
            p.expr = text.map(|text| effectcraft_project::Expression { text, enabled: true });
            g.children.push(p.into());
        }
        // Limited to a mask, an effect lies over the layer: Magnify's None then shows it around the circle.
        // shortcut: only Magnify leaves out the layer itself; do it for others if a preset needs it.
        let over = effect == "ec.distort.magnify" && !self.limits.is_empty();
        let mut p = vec![];
        crate::fx_names::props(g, &mut p);
        if over && let Some(p) = p.iter_mut().find(|p| p.match_id == "blendingMode" && p.value == Value::Enum(0)) {
            p.value = Value::Enum(1);
        }
        p.retain(|p| p.ui == ParamUi::Mask);
        if p.len() == self.masks.len() {
            p.into_iter().zip(self.masks).for_each(|(p, n)| p.value = Value::Scalar(n));
        }
    }
}

/// The mask number (`tdli`) a text layer's saved Path Options hold.
fn mask_number(options: &Chunk<'_>) -> Option<u32> {
    let Body::List { children, .. } = &options.body else { return None };
    let i = children.iter().position(|c| is_tdmn(c, "ADBE Text Path"))?;
    let Body::List { children: path, .. } = &children.get(i + 1)?.body else { return None };
    let Body::Data(raw) = &path.iter().find(|c| c.is(b"tdli"))?.body else { return None };
    Some(u32::from_be_bytes(raw.get(..4)?.try_into().ok()?)).filter(|n| *n < 1000)
}

/// After Effects takes `if (a) 100 else 0`, JavaScript wants a semicolon before the `else` (MoGlyph).
/// shortcut: one-line formulas only, with the word `else` once; parse them if longer ones turn up.
fn with_semicolon(text: String) -> String {
    let line = text.trim();
    match line.split_once(" else ") {
        Some((a, b)) if line.starts_with("if") && !line.contains(['\n', '\r', '{']) && !b.contains(" else ") && !a.trim_end().ends_with(';') => {
            format!("{a}; else {b}")
        }
        _ => text,
    }
}

/// The match names of the settings in an effect's `sspc` whose slider runs from 0 to 1
/// (`pard`: type 2 at byte 15, the maximum in 65536ths at byte 128).
fn unit_sliders(c: &Chunk<'_>, out: &mut Vec<String>) {
    let (Body::List { children, .. } | Body::Chunks(children)) = &c.body else { return };
    for w in children.windows(2) {
        if let [name, pard] = w
            && let (Some(name), Body::Data(raw)) = (tdmn_name(name), &pard.body)
            && pard.id == *b"pard"
            && raw.get(15) == Some(&2)
            && raw.get(128..132) == Some(&[0, 1, 0, 0])
        {
            out.push(name);
        }
    }
    children.iter().for_each(|c| unit_sliders(c, out));
}

/// Match name and label of the checkboxes in an effect's `sspc`: their own name is empty or a
/// space, the words beside the box (`pdnm`) say what they do.
fn checkbox_labels(c: &Chunk<'_>, out: &mut Vec<(String, String)>) {
    let (Body::List { children, .. } | Body::Chunks(children)) = &c.body else { return };
    for w in children.windows(3) {
        let [name, pard, pdnm] = w else { continue };
        let label = match &pdnm.body {
            Body::Chunks(c) => c.first().and_then(|c| if let Body::Data(raw) = &c.body { Some(&raw[..]) } else { None }),
            Body::Data(raw) => raw.get(8..), // `Utf8` and its length
            _ => None,
        };
        if let (Some(name), Body::Data(raw), Some(label)) = (tdmn_name(name), &pard.body, label)
            && (pard.id, pdnm.id) == (*b"pard", *b"pdnm")
            && raw.get(15) == Some(&4)
        {
            out.push((name, String::from_utf8_lossy(label).trim_matches(['\0', ' ']).to_string()));
        }
    }
    children.iter().for_each(|c| checkbox_labels(c, out));
}

/// The Source Text the importer does not read: its keyframes, and documents from before CS5, whose
/// fields have names (`TextObjects`) instead of numbers. `None` for the usual single text.
/// shortcut: words, size and centring only, every key in the first one's style; read each document's style if a preset changes it.
fn texts(btds: &Chunk<'_>, first: &TextDoc) -> Option<(Value, Vec<Keyframe>)> {
    let Body::List { children, .. } = &btds.body else { return None };
    let dict = parse_text_dict(children.iter().find(|c| c.is_list(b"btdk"))?.bytes()?);
    let get = |v: &TextValue, path: &[&str]| path.iter().try_fold(v.clone(), |v, k| if *k == "[0]" { v.at(0).cloned() } else { v.get(k).cloned() });
    let old = get(&dict, &["DocumentObjects", "TextObjects"]);
    let mut style = first.clone();
    let (list, at): (_, &[&str]) = match &old {
        Some(objects) => {
            let model = get(objects, &["[0]", "Model"])?;
            let features = |run: &str, sheet: &str| get(&model, &[run, "RunArray", "[0]", "RunData", sheet, "Features"]);
            if let Some(size) = features("StyleRun", "StyleSheet").and_then(|f| f.get("FontSize")?.as_f64()).filter(|s| *s > 0.0) {
                style.size = size;
            }
            if features("ParagraphRun", "ParagraphSheet").and_then(|f| f.get("Justification")?.as_i64()) == Some(2) {
                style.justify = Justify::Center;
            }
            (objects.clone(), &["Model", "Text"])
        }
        None => (get(&dict, &["1", "1"])?, &["0", "0"]),
    };
    let TextValue::Array(list) = list else { return None };
    let docs: Vec<Value> = list
        .iter()
        .filter_map(|d| {
            let text = get(d, at)?;
            let mut doc = style.clone();
            doc.set_text(&text.as_str()?.trim_end_matches('\r').replace('\r', "\n"));
            Some(Value::Text(Box::new(doc)))
        })
        .collect();
    let times = key_times(children.iter().find(|c| c.is_list(b"tdbs"))?).filter(|t| t.len() == docs.len()).unwrap_or_default();
    if old.is_none() && times.len() < 2 {
        return None;
    }
    let keys = times.into_iter().zip(&docs).map(|(t, d)| Keyframe::new(t, d.clone()).hold()).collect();
    Some((docs.first()?.clone(), keys))
}

/// The key times of a property record (`lhd3`: the count at byte 10; `ldat`: a key's time leads its
/// record; `tdb4`: the units in a second at byte 12).
fn key_times(tdbs: &Chunk<'_>) -> Option<Vec<Tick>> {
    let Body::List { children, .. } = &tdbs.body else { return None };
    let Body::List { children: list, .. } = &children.iter().find(|c| c.is_list(b"list"))?.body else { return None };
    let data = |of: &[Chunk<'_>], id: &[u8; 4]| of.iter().find(|c| c.id == *id).and_then(|c| c.bytes().map(<[u8]>::to_vec));
    let u32_at = |b: &[u8], i: usize| Some(u32::from_be_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?));
    let per_second = f64::from(u32_at(&data(children, b"tdb4")?, 12)?);
    let (head, body) = (data(list, b"lhd3")?, data(list, b"ldat")?);
    let count = usize::from(u16::from_be_bytes(head.get(10..12)?.try_into().ok()?));
    let stride = body.len().checked_div(count)?;
    if per_second <= 0.0 || stride < 4 {
        return None;
    }
    body.chunks_exact(stride).map(|k| Some(Tick::from_seconds_f64(f64::from(u32_at(k, 0)?.cast_signed()) / per_second))).collect()
}

/// Whether a group's property was never set (its `tdsb` has bit 2).
fn unused(b: &Chunk<'_>) -> bool {
    match &b.body {
        Body::List { children, .. } => children.iter().any(|x| x.id == *b"tdsb" && matches!(&x.body, Body::Data(f) if f.last().is_some_and(|v| v & 2 != 0))),
        _ => false,
    }
}

/// The saved group at `parent`: whole, or built from its members saved one by one (as MoGlyph does).
fn saved_group(saved: &[Saved], parent: &[&str]) -> Option<Chunk<'static>> {
    let under = |s: &Saved, len: usize| s.path.len() == len && s.path.iter().zip(parent).all(|(a, b)| a == b) && s.body.is_list(b"tdgp");
    if let Some(s) = saved.iter().find(|s| under(s, parent.len())) {
        let mut b = s.body.clone();
        unused_dropped(&mut b);
        return Some(b);
    }
    let each: Vec<_> = saved.iter().filter(|s| under(s, parent.len() + 1)).collect();
    (!each.is_empty()).then(|| {
        let mut group = vec![Chunk::data(*b"tdsb", vec![0, 0, 0, 1]), tdsn(NO_NAME)];
        for s in each {
            let Some(name) = s.path.get(parent.len()) else { continue };
            let mut b = s.body.clone();
            names_as_in_aep(&mut b);
            unused_dropped(&mut b);
            group.push(tdmn(name));
            group.extend(s.mkif.clone());
            group.push(b);
        }
        group.push(tdmn(GROUP_END));
        Chunk::list(*b"tdgp", group)
    })
}

/// The preset's entries: each saved property path (match names) with its body, paired in order.
/// After Effects writes every path first, then every body; a text document's body is two lists.
fn saved_entries(chunks: &[Chunk<'_>]) -> Vec<Saved> {
    let Some(besc) = chunks.iter().find(|c| c.is_list(b"besc")) else { return Vec::new() };
    let Body::List { children, .. } = &besc.body else { return Vec::new() };
    let mut paths = std::collections::VecDeque::new();
    let mut out = Vec::new();
    let mut mkif = None;
    for c in children {
        if c.is_list(b"tdsp") {
            let p = path_of(c);
            if p.0.last().is_some_and(|n| n != "ADBE End of path sentinel") {
                paths.push_back(p);
            }
        } else if c.is(b"mkif") {
            mkif = Some(c.clone().into_owned());
        } else if matches!(&c.body, Body::List { .. }) && !c.is_list(b"btgu") {
            let Some((path, at)) = paths.pop_front() else { break };
            let mut body = c.clone().into_owned();
            exprs_as_in_aep(&mut body);
            if body.is_list(b"sspc") {
                title_as_in_aep(&mut body);
            }
            // The whole Text Properties group: its members, as saved one by one.
            if let ([group], Body::List { children, .. }) = (&path[..], &body.body)
                && group == TEXT
            {
                for w in children.windows(2) {
                    if let [name, body] = w
                        && let Some(name) = tdmn_name(name).filter(|n| n != GROUP_END)
                        && !unused(body)
                    {
                        out.push(Saved { path: vec![group.clone(), name], at: vec![0, 0], body: body.clone(), mkif: None });
                    }
                }
                continue;
            }
            out.push(Saved { path, at, body, mkif: mkif.take() });
        }
    }
    out
}

/// Effects of which only some settings were saved (`Effect Parade / effect / setting`): each as a whole
/// effect holding those, the way After Effects applies them. `tdix` is the setting's place.
/// Last, the names of its saved settings.
/// shortcut: numbers and points, all the one preset seen with them has.
fn settings_alone(saved: &[Saved]) -> Vec<(String, Chunk<'static>, Vec<String>)> {
    let mut effects: Vec<(&str, usize, BTreeMap<usize, (&str, &Chunk<'static>)>)> = vec![];
    for s in saved {
        let ([parade, effect, setting], [_, nth, place]) = (&s.path[..], &s.at[..]) else { continue };
        if parade != PARADE || !s.body.is_list(b"tdbs") || *place > 512 {
            continue;
        }
        match effects.iter_mut().find(|(e, n, _)| e == effect && n == nth) {
            Some((_, _, settings)) => {
                settings.insert(*place, (setting, &s.body));
            }
            None => effects.push((effect, *nth, BTreeMap::from([(*place, (setting.as_str(), &s.body))]))),
        }
    }
    let whole = |(effect, _, settings): (&str, usize, BTreeMap<usize, (&str, &Chunk<'static>)>)| {
        let count = settings.keys().last().map_or(1, |n| n + 1);
        let mut kinds = vec![Chunk::data(*b"parn", u32::try_from(count).unwrap_or(1).to_be_bytes().to_vec())];
        let mut values = vec![Chunk::data(*b"tdsb", vec![0, 0, 0, 1]), tdsn(NO_NAME)];
        let mut names = vec![];
        for i in 0..count {
            // Byte 15 is the kind (0 the layer, 9 nothing to read, 6 a point, 3 an angle: a number as it is), then the name.
            let mut kind = if i == 0 { 0 } else { 9 };
            let mut label = vec![];
            let mut name = format!("{effect}-unsaved{i}");
            if let Some((setting, tdbs)) = settings.get(&i)
                && let Body::List { children, .. } = &tdbs.body
            {
                name = (*setting).to_string();
                let two = children.iter().find(|c| c.is(b"tdb4")).and_then(Chunk::bytes).and_then(|b| b.get(3).copied()) == Some(2);
                kind = if two { 6 } else { 3 };
                let saved = children.iter().find(|c| c.is(b"tdsn")).and_then(|c| if let Body::Chunks(c) = &c.body { c.first()?.bytes() } else { None });
                label = saved.unwrap_or_default().iter().copied().filter(|b| *b != 0).take(31).collect();
                names.push(String::from_utf8_lossy(&label).into_owned());
                values.extend([tdmn(setting), (*tdbs).clone()]);
            }
            let mut pard = vec![0_u8; 15];
            pard.extend([kind, u8::try_from(label.len()).unwrap_or(0)]);
            pard.extend(label);
            pard.resize(148, 0);
            kinds.extend([tdmn(&name), Chunk::data(*b"pard", pard)]);
        }
        values.push(tdmn(GROUP_END));
        let title = Chunk {
            id: *b"fnam",
            body: Body::Chunks(vec![Chunk::data(*b"Utf8", crate::fx_names::title(effect).unwrap_or(effect).as_bytes().to_vec())]),
            pad: None,
        };
        (effect.to_string(), Chunk::list(*b"sspc", vec![title, Chunk::list(*b"parT", kinds), Chunk::list(*b"tdgp", values)]), names)
    };
    effects.into_iter().map(whole).collect()
}

fn title_as_in_aep(sspc: &mut Chunk<'static>) {
    let Body::List { children, .. } = &mut sspc.body else { return };
    let Some(Chunk { body: Body::List { children: values, .. }, .. }) = children.iter_mut().find(|c| c.is_list(b"tdgp")) else { return };
    name_as_in_aep(values);
}

/// Expressions and paths in the `.aep` form: older presets (After Effects CS6) keep one in an `expr` chunk
/// of NUL-ended Latin-1 text, a project in a `Utf8` chunk.
fn exprs_as_in_aep(c: &mut Chunk<'static>) {
    match &mut c.body {
        Body::List { children, .. } | Body::Chunks(children) => children.iter_mut().for_each(exprs_as_in_aep),
        Body::Data(raw) if c.id == *b"expr" => {
            let text: String = raw.split(|b| *b == 0).next().unwrap_or_default().iter().map(|b| char::from(*b)).collect();
            *c = Chunk::data(*b"Utf8", text.into_bytes());
        }
        // A path's points are fractions of its box in a project, but pixels already in a preset.
        Body::Data(raw) if c.id == *b"shph" && raw.len() >= 20 => {
            let mut raw = raw.to_vec();
            raw.splice(4..20, [0.0_f32, 0.0, 1.0, 1.0].into_iter().flat_map(f32::to_be_bytes));
            *c = Chunk::data(*b"shph", raw);
        }
        _ => {}
    }
}

/// Older presets (After Effects CS6) store every property of an animator, the ones never added
/// flagged in their `tdsb` (bit 2, `00 00 00 03`); a project holds only the added ones. Those are
/// dropped, else they would apply (a Character Value of 0 blanks every character).
fn unused_dropped(c: &mut Chunk<'static>) {
    let Body::List { children, .. } = &mut c.body else { return };
    for i in 1..children.len() {
        if let Some([name, group]) = children.get_mut(i - 1..=i)
            && tdmn_name(name).as_deref() == Some("ADBE Text Animator Properties")
            && let Body::List { children: props, .. } = &mut group.body
        {
            let mut k = 0;
            while let Some([name, body]) = props.get(k..k + 2) {
                if tdmn_name(name).is_some() && unused(body) {
                    props.drain(k..k + 2);
                } else {
                    k += 1;
                }
            }
        }
    }
    children.iter_mut().for_each(unused_dropped);
}

/// Every group name inside `c` (an animator's, its selectors'...) in the `.aep` form.
fn names_as_in_aep(c: &mut Chunk<'static>) {
    if let Body::List { children, .. } = &mut c.body {
        name_as_in_aep(children);
        children.iter_mut().for_each(names_as_in_aep);
    }
}

/// A group's name (its `tdsn`) in the `.aep` form: a preset may store it as plain bytes.
fn name_as_in_aep(values: &mut [Chunk<'static>]) {
    let Some(tdsn) = values.iter_mut().find(|c| c.is(b"tdsn")) else { return };
    if let Body::Data(raw) = &tdsn.body
        && !raw.starts_with(b"Utf8")
    {
        let title = String::from_utf8_lossy(raw.split(|b| *b == 0).next().unwrap_or_default()).into_owned();
        *tdsn = self::tdsn(&title);
    }
}

/// A saved path: its match names, and each one's number among its namesakes (`tdix`, -1 when it has none).
fn path_of(c: &Chunk<'_>) -> (Vec<String>, Vec<usize>) {
    let Body::List { children, .. } = &c.body else { return Default::default() };
    children
        .iter()
        .filter_map(|s| match &s.body {
            Body::List { children, .. } => {
                let name = children.iter().filter(|k| k.is(b"tdmn")).find_map(tdmn_name)?;
                let at = children.iter().find(|k| k.is(b"tdix")).and_then(|k| match &k.body {
                    Body::Data(raw) => raw.get(..4)?.try_into().ok().map(i32::from_be_bytes),
                    _ => None,
                });
                Some((name, at.and_then(|i| usize::try_from(i).ok()).unwrap_or(0)))
            }
            _ => None,
        })
        .unzip()
}

fn find_list<'c>(chunks: &'c mut [Chunk<'static>], list_type: &[u8; 4]) -> Option<&'c mut Chunk<'static>> {
    for c in chunks {
        if c.is_list(list_type) {
            return Some(c);
        }
        if let Body::List { children, .. } | Body::Chunks(children) = &mut c.body
            && let Some(found) = find_list(children, list_type)
        {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn a_control_set_is_not_a_missing_effect() {
        // shortcut: reads the installed preset, skipped elsewhere.
        let Ok(b) = std::fs::read(r"C:\Program Files\Adobe\Adobe After Effects 2027\Support Files\Presets\Legacy\Separate XYZ Position.ffx") else { return };
        let p = read(&b, [1920.0, 1080.0]).unwrap();
        assert!(p.unmatched.is_empty(), "{:?}", p.unmatched);
        assert!(matches!(&p.effects[0].kind, GroupKind::Effect { effect } if effect == "Pseudo/ADBE Separate XYZ Position"));
    }

    #[test]
    fn the_first_key_of_a_preset_moves_to_zero() {
        let key = |t: i64| json!({"time": t, "value": 1});
        let mut doc = json!({"effects": [{"children": [{"keys": [key(700), key(900)]}]}], "properties": [{"path": "transform/opacity", "keys": [key(500)]}], "masks": []});
        let mut first = i64::MAX;
        each_key_time(&mut doc, &mut |t| first = first.min(*t));
        each_key_time(&mut doc, &mut |t| *t -= first);
        assert_eq!(doc["effects"][0]["children"][0]["keys"], json!([key(200), key(400)]));
        assert_eq!(doc["properties"][0]["keys"], json!([key(0)]));
    }

    #[test]
    fn only_rifx_fafx_is_a_preset() {
        assert!(is_ffx(b"RIFX\0\0\0\x04FaFX"));
        assert!(!is_ffx(b"RIFX\0\0\0\x04Egg!"));
        assert!(!is_ffx(b"{\"effectcraftAnimationPreset\":4}"));
        assert!(read(b"{}", [100.0; 2]).is_err());
        // A preset container with nothing in it is refused, not an empty list.
        assert!(read(b"RIFX\0\0\0\x04FaFX", [100.0; 2]).is_err());
    }

    #[test]
    fn saved_pieces_make_their_groups_once() {
        let name = |s: &str| s.to_string();
        let piece = |leaf: &str| Saved { path: vec![name("A"), name("B"), name(leaf)], at: vec![0, 1, 0], body: Chunk::list(*b"tdbs", vec![]), mkif: None };
        let mut kids = vec![tdmn(GROUP_END)];
        for p in [piece("x"), piece("y"), piece("x")] {
            put(&mut kids, &p.path, &p.at, &p);
        }
        let names = |c: &[Chunk<'_>]| c.iter().filter(|c| c.is(b"tdmn")).filter_map(tdmn_name).collect::<Vec<_>>();
        assert_eq!(names(&kids), ["A", GROUP_END]);
        let Body::List { children: a, .. } = &kids[1].body else { panic!("no group") };
        // The second B holds both pieces; the repeated one replaced the first.
        assert_eq!(names(a), ["B", "B", GROUP_END]);
        let last = a.iter().rfind(|c| c.is_list(b"tdgp")).unwrap();
        let Body::List { children: b, .. } = &last.body else { panic!("no group") };
        assert_eq!(names(b), ["x", "y", GROUP_END]);
    }

    #[test]
    fn after_effects_own_presets_bring_masks_and_text_options() {
        // shortcut: reads After Effects' own presets when installed, skipped elsewhere.
        let root = std::path::Path::new(r"C:\Program Files\Adobe\Adobe After Effects 2027\Support Files\Presets");
        let load = |p: &str| std::fs::read(root.join(p)).ok().map(|b| read(&b, [100.0; 2]).unwrap_or_else(|e| panic!("{p}: {e}")));
        let Some(scoop) = load(r"Legacy\Left Third - scoop mask NTSC.ffx") else { return };
        assert_eq!(scoop.masks.len(), 4);
        // Magnify limited to a mask lies over the layer, though the file says Blending Mode None.
        let mut magnify = load(r"Image - Utilities\Magnify & Preserve Alpha.ffx").unwrap();
        let mut p = vec![];
        crate::fx_names::props(&mut magnify.effects[0], &mut p);
        assert_eq!(p.iter().find(|p| p.match_id == "blendingMode").map(|p| &p.value), Some(&Value::Enum(1)));
        assert!(matches!(magnify.masks[0].kind, GroupKind::Mask { mode: effectcraft_project::MaskMode::None, .. }));
        // Its points stay as saved, in pixels from the layer's centre.
        let edge = scoop.masks[0]
            .get("path")
            .and_then(|p| if let Value::Path(p) = &p.value { Some(p.vertices.iter().map(|v| v[0]).fold(f64::MAX, f64::min)) } else { None });
        assert!(edge.is_some_and(|x| (-1000.0..0.0).contains(&x)), "{edge:?}");
        assert!(!load(r"Transitions - Wipes\Band Wipe - Build HD.ffx").unwrap().masks.is_empty());
        assert!(!load(r"Legacy\Blue Flash.ffx").unwrap().animators.is_empty());
        let path = load(r"Text\Paths\Loop In and Out.ffx").unwrap();
        assert_eq!(path.masks.len(), 1);
        assert!(path.properties.iter().any(|(p, v)| p == "text/pathOptions/path" && v.value == Value::Enum(1)));
        assert!(path.properties.iter().any(|(p, v)| p == "text/pathOptions/firstMargin" && !v.keys.is_empty()));
    }

    #[test]
    fn points_keep_the_saved_layers_size_and_own_layer_settings_the_marker() {
        // shortcut: reads After Effects' own presets when installed, skipped elsewhere.
        let root = std::path::Path::new(r"C:\Program Files\Adobe\Adobe After Effects 2027\Support Files\Presets");
        let load = |p: &str| std::fs::read(root.join(p)).ok().map(|b| read(&b, [1920.0, 1080.0]).unwrap());
        let values = |mut p: Preset| {
            let mut all = vec![];
            p.effects.iter_mut().for_each(|g| crate::fx_names::props(g, &mut all));
            all.into_iter().map(|p| (p.name.clone(), p.value.clone())).collect::<Vec<_>>()
        };
        let Some(inset) = load(r"Legacy\Fly to Inset.ffx") else { return };
        let at = values(inset).into_iter().find(|(n, _)| n.trim() == "Target Position").unwrap().1.as_vec2();
        // Saved from 720 x 480 with 0.9 wide pixels.
        assert!((at[0] - 475.2).abs() < 0.01 && (at[1] - 128.4).abs() < 0.01, "{at:?}");
        // Saved at 528, 130 in a composition with 0.9 wide pixels; After Effects sets 475.2.
        let torn = load(r"Legacy\Inset Video - torn edges.ffx").unwrap();
        let at = torn.properties.iter().find(|(p, _)| p == "transform/position").unwrap().1.value.as_vec2();
        assert!((at[0] - 475.2).abs() < 0.01 && (at[1] - 130.0).abs() < 0.01, "{at:?}");
        // Turned about X, which makes the layer 3D; its text's words and formula come as one group.
        let circle = load(r"Legacy\3D Rotate around Circle.ffx").unwrap();
        assert!(circle.properties.iter().any(|(p, v)| p == "transform/rotationX" && v.value == Value::Scalar(-90.0)));
        let numbers = load(r"Behaviors\Random Whole Numbers.ffx").unwrap();
        assert!(numbers.properties.iter().any(|(p, v)| p == "text/sourceText" && v.expr.is_some()));
        let boxed = values(load(r"Text\Expressions\2D Text Box (Mask & Effects).ffx").unwrap());
        assert!(boxed.contains(&("Fill Mask".into(), Value::Scalar(1.0))), "{boxed:?}");
        let foil = values(load(r"Synthetics\Chip Foil.ffx").unwrap());
        assert!(foil.contains(&("Contrast".into(), Value::Scalar(1200.0))), "{foil:?}");
        assert!(foil.contains(&("Take Matte From Layer".into(), Value::Layer(Some(OWN_LAYER)))), "{foil:?}");
        let pixels = load(r"Transitions - Dissolves\Pixelated Dissolve.ffx").unwrap();
        let faded = pixels.effects.iter().filter_map(|g| g.prop(EFFECT_OPACITY)).collect::<Vec<_>>();
        assert!(matches!(&faded[..], [p] if p.expr.is_some()), "{faded:?}");
        // A point with a formula follows the layer it lands on.
        let foil = values(read(&std::fs::read(root.join(r"Synthetics\Chip Foil.ffx")).unwrap(), [640.0, 360.0]).unwrap());
        assert!(foil.contains(&("Offset Turbulence".into(), Value::Vec2([320.0, 180.0]))), "{foil:?}");
        // Two effects of which only one setting each was saved.
        let wipe = std::env::var_os("EFFECTCRAFT_TEST_CARD_WIPE_PRESET").and_then(|p| std::fs::read(p).ok()).map(|b| read(&b, [1920.0, 1080.0]).unwrap());
        if let Some(wipe) = wipe {
            let ids = wipe.effects.iter().map(|g| g.match_id.clone()).collect::<Vec<_>>();
            assert_eq!(ids, ["ec.transition.cardwipe", "ec.generate.cclightsweep"]);
            assert_eq!(wipe.effects[0].prop("completion").map(|p| p.keys.len()), Some(2));
        }
        let sepia = values(load(r"Image - Creative\Colorize - sepia.ffx").unwrap());
        // Written with one more mark in its state (0x201).
        let flicker = values(load(r"Transitions - Dissolves\Flickering Opacity - at layer in.ffx").unwrap());
        assert!(flicker.contains(&("Slider".into(), Value::Scalar(100.0))), "{flicker:?}");
        assert!(sepia.contains(&("Second Layer".into(), Value::Layer(Some(OWN_LAYER)))), "{sepia:?}");
        assert!(sepia.contains(&("Second Layer Opacity".into(), Value::Scalar(100.0))), "{sepia:?}");
        // Named only beside the box, and a separator in a popup's items.
        let holdout = values(load(r"Legacy\Lower Third Holdout - darken.ffx").unwrap());
        assert!(holdout.contains(&("Preserve Transparency".into(), Value::Bool(true))), "{holdout:?}");
        assert!(holdout.contains(&("Blending Mode".into(), Value::Enum(10))), "{holdout:?}");
    }

    #[test]
    fn shape_presets_keep_dashes_and_path_operations() {
        // shortcut: reads After Effects' own presets when installed, skipped elsewhere.
        let root = std::path::Path::new(r"C:\Program Files\Adobe\Adobe After Effects 2027\Support Files\Presets\Shapes");
        let load = |p: &str| {
            let mut p = std::fs::read(root.join(p)).ok().map(|b| read(&b, [1920.0, 1080.0]).unwrap())?;
            let mut all = vec![];
            p.shapes.iter_mut().for_each(|g| crate::fx_names::props(g, &mut all));
            Some(all.into_iter().map(|p| (p.match_id.clone(), p.value.clone())).collect::<Vec<_>>())
        };
        let Some(marquee) = load(r"Elements\Marquee Chasers.ffx") else { return };
        let has = |v: &[(String, Value)], id: &str, x: f64| v.iter().any(|(m, v)| m == id && *v == Value::Scalar(x));
        assert!(has(&marquee, "dash", 40.0) && has(&marquee, "gap", 40.0), "{marquee:?}");
        assert!(has(&load(r"Elements\Crinkle Cut Sticker.ffx").unwrap(), "ridges", 22.0));
        assert!(has(&load(r"Sprites - Still\Holy Light.ffx").unwrap(), "amount", -121.0));
        assert!(has(&load(r"Elements\Burst Pop.ffx").unwrap(), "seed", 42.0));
    }

    #[test]
    fn a_state_keeps_only_written_or_default() {
        let mut raw = b"LIST....tdbstdsb\0\0\0\x04\0\0\x20\x01tdsn tdgptdsb\0\0\0\x04\0\0\x04\x01".to_vec();
        plain_states(&mut raw);
        // A group's state (`tdgp`) stays.
        assert_eq!(raw, b"LIST....tdbstdsb\0\0\0\x04\0\0\0\x01tdsn tdgptdsb\0\0\0\x04\0\0\x04\x01");
    }

    #[test]
    fn colour_cycles_gradients_and_formulas_in_other_units() {
        let mut raw = vec![0u8; 520];
        raw[..8].copy_from_slice(&[0, 0, 0x80, 0, 255, 255, 0, 51]);
        raw[8..16].copy_from_slice(&[0, 0, 0x10, 0, 255, 9, 9, 9]); // left over, not used
        raw[515] = 1;
        assert_eq!(cycle(&raw).as_deref(), Some("0.50000:1.0000,0.0000,0.2000,1.0000"));
        assert_eq!(cycle(&raw[..100]), None);
        let xml = "<key>Gradient Color Data</key><key>Stops Alpha</key><array><float>0</float><float>0.5</float><float>1</float></array><key>Stops Color</key><array><float>0</float><float>0.5</float><float>1</float><float>0.2</float><float>0.2</float><float>1</float></array>";
        let g = gradient(&Chunk::list(*b"GCst", vec![Chunk::data(*b"Utf8", xml.as_bytes().to_vec())])).unwrap();
        assert_eq!((g.colors, g.opacities), (vec![(0.0, [1.0, 0.2, 0.2, 1.0])], vec![(0.0, 1.0)]));
        assert!(in_units("value", 0.5).contains("eval(`value`)"));
        assert!(in_units("a = `x`", 0.5).contains("eval(\"a = `x`\")"));

        let root = std::path::Path::new(r"C:\Program Files\Adobe\Adobe After Effects 2027\Support Files\Presets");
        let load = |f: &str| Some(read(&std::fs::read(root.join(f)).ok()?, [960.0, 540.0]).unwrap());
        let Some(inset) = load(r"Legacy\Fly to Inset.ffx") else { return };
        let text = format!("{:?}", inset.effects);
        assert!(text.contains("0.39215686274509803"), "the shadow's opacity, of 255 there and 100 here");
        assert!(!inset.skipped.iter().any(|l| l.contains("the expression on parameter")), "{:?}", inset.skipped);
        let foil = load(r"Synthetics\Chip Foil.ffx").unwrap();
        assert!(format!("{:?}", foil.effects).contains("0.00278:0.1686,0.0000,0.3020,1.0000"), "{:?}", foil.effects);
        let infrared = load(r"Image - Creative\Colorize - infrared.ffx").unwrap();
        assert!(format!("{:?}", infrared.effects).contains("-33.0"), "the reds' own setting: {:?}", infrared.effects);
    }

    #[test]
    fn an_else_without_a_semicolon_gets_one() {
        let fix = |t: &str| with_semicolon(t.into());
        assert_eq!(fix("if(effect(\"M\")(\"Mode\")==2)100 else 0"), "if(effect(\"M\")(\"Mode\")==2)100; else 0");
        for same in ["if (a) { 1 } else { 0 }", "if (a) 1; else 0", "x = \"or else no\"", "a ? 1 : 0"] {
            assert_eq!(fix(same), same);
        }
    }

    #[test]
    fn text_animators_keep_wiggles_depth_and_old_names() {
        let load = |f: &str| {
            let p = std::path::Path::new(r"C:\Program Files\Adobe\Adobe After Effects 2027\Support Files\Presets").join(f);
            Some(read(&std::fs::read(p).ok()?, [1920.0, 1080.0]).unwrap())
        };
        let Some(flying) = load(r"Text\Organic\Flying Formation.ffx") else { return };
        assert!(flying.animators.iter().any(|a| a.group("selectors/wigglySelector").is_some()));
        let ribbons = load(r"Legacy\Twisty Ribbons.ffx").unwrap();
        assert_eq!(ribbons.animators[0].prop("properties/scale").unwrap().value, Value::Vec3([100.0, -100.0, 100.0]));
        assert!(!ribbons.properties.iter().any(|(p, _)| p == "text/perChar3d"));
        let flip = load(r"Text\3D Text\3D Flip In Rotate X.ffx").unwrap();
        assert!(flip.properties.iter().any(|(p, _)| p == "text/perChar3d"));
        assert!(flip.animators.iter().any(|a| a.prop("properties/rotationX").is_some()));
    }

    #[test]
    fn a_preset_that_changes_its_words_keeps_them() {
        let root = std::path::Path::new(r"C:\Program Files\Adobe\Adobe After Effects 2027\Support Files\Presets");
        let load = |p: &str| {
            let b = std::fs::read(root.join(p)).ok()?;
            read(&b, [1920.0, 1080.0]).unwrap().properties.into_iter().find(|(p, _)| p == "text/sourceText").map(|(_, p)| p)
        };
        let word = |v: &Value| if let Value::Text(d) = v { d.text.clone() } else { String::new() };
        // Before CS5 (named fields), then the numbered ones.
        let Some(old) = load(r"Legacy\Contract - Expand.ffx") else { return };
        assert!(word(&old.value).starts_with("contract\ncontract"), "{:?}", old.value);
        assert_eq!(old.keys.len(), 7);
        assert!(word(&old.keys[2].value).starts_with("expand\ncontract"), "{:?}", old.keys[2].value);
        assert!((old.keys[1].time.seconds() - 2000.0 / 2997.0).abs() < 1e-6);
        let dir = std::fs::read_dir(root.join("Text")).unwrap().flatten().map(|d| d.path().join("Pop Buzz Words.ffx")).find(|p| p.exists()).unwrap();
        let pop = load(dir.to_str().unwrap()).unwrap();
        assert_eq!(pop.keys.len(), 6);
        assert_ne!(word(&pop.keys[0].value), word(&pop.keys[1].value));
    }

    #[test]
    fn a_whole_effects_group_brings_its_effects() {
        // shortcut: a Duik preset (Duik writes preset_bone.ffx on its first run) named by EFFECTCRAFT_TEST_DUIK_PRESET, skipped without; a checked-in fixture when one is allowed.
        let Some(bytes) = std::env::var_os("EFFECTCRAFT_TEST_DUIK_PRESET").and_then(|p| std::fs::read(p).ok()) else { return };
        assert!(!read(&bytes, [100.0; 2]).unwrap().effects.is_empty());
    }

    #[test]
    fn shape_contents_come_with_the_preset() {
        // shortcut: a Duik shape preset (Duik writes preset_null.ffx on its first run) named by EFFECTCRAFT_TEST_DUIK_SHAPE_PRESET, skipped without.
        let Some(bytes) = std::env::var_os("EFFECTCRAFT_TEST_DUIK_SHAPE_PRESET").and_then(|p| std::fs::read(p).ok()) else { return };
        assert!(!read(&bytes, [100.0; 2]).unwrap().shapes.is_empty());
    }

    #[test]
    fn a_shape_group_saved_alone_comes_with_the_preset() {
        // shortcut: the joystick base Joysticks 'n Sliders writes on its first run, named by EFFECTCRAFT_TEST_JOYSTICK_PRESET, skipped without.
        let Some(bytes) = std::env::var_os("EFFECTCRAFT_TEST_JOYSTICK_PRESET").and_then(|p| std::fs::read(p).ok()) else { return };
        let p = read(&bytes, [100.0; 2]).unwrap();
        assert_eq!(p.shapes.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Group 1"]);
        assert!(!p.shapes[0].children.is_empty());
    }

    #[test]
    fn blinking_opacity_brings_its_sliders_and_opacity_expression() {
        // shortcut: reads After Effects' own preset when installed, skipped elsewhere; a checked-in fixture when one is allowed.
        let path = r"C:\Program Files\Adobe\Adobe After Effects 2027\Support Files\Presets\Behaviors\Blinking Opacity.ffx";
        let Ok(bytes) = std::fs::read(path) else { return };
        let p = read(&bytes, [100.0; 2]).unwrap();
        assert_eq!(p.effects.len(), 4);
        let (path, op) = p.properties.first().expect("the opacity property");
        assert_eq!(path, "transform/opacity");
        assert!(op.expr.as_ref().is_some_and(|e| e.text.contains("Min Opacity")), "{:?}", op.expr);
    }

    #[test]
    fn text_animators_come_with_the_preset() {
        // shortcut: reads an installed MoGlyph FX cloner preset (a text animator and its controls), skipped elsewhere; a checked-in fixture when one is allowed.
        let path = r"C:\Program Files\Adobe\Adobe After Effects 2027\Support Files\Scripts\ScriptUI Panels\MoGlyphAssets\Presets\Moglyph_CLONER_Linear.ffx";
        let Ok(bytes) = std::fs::read(path) else { return };
        let p = read(&bytes, [100.0; 2]).unwrap();
        assert!(!p.animators.is_empty());
        assert!(p.animators.iter().all(|a| a.match_id == "animator"));
        // MoGlyph finds its animator by name.
        assert!(p.animators.iter().any(|a| a.name == "CLONER Transform"), "{:?}", p.animators.iter().map(|a| &a.name).collect::<Vec<_>>());
        // Its selectors keep their names too.
        let names = format!("{:?}", p.animators);
        assert!(!names.contains("Range Selector 1"), "selector names lost");
    }

    #[test]
    fn masks_come_with_the_preset() {
        // shortcut: reads the installed MoGlyph Spline cloner preset (a mask named SPLINE), skipped elsewhere.
        let path = r"C:\Program Files\Adobe\Adobe After Effects 2027\Support Files\Scripts\ScriptUI Panels\MoGlyphAssets\Presets\Moglyph_CLONER_Spline.ffx";
        let Ok(bytes) = std::fs::read(path) else { return };
        let p = read(&bytes, [100.0; 2]).unwrap();
        assert_eq!(p.masks.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["SPLINE"]);
        assert!(!p.animators.is_empty() && !p.effects.is_empty());
    }

    #[test]
    fn source_text_comes_with_the_preset() {
        // shortcut: reads the installed MoGlyph Linear cloner preset, skipped elsewhere.
        let path = r"C:\Program Files\Adobe\Adobe After Effects 2027\Support Files\Scripts\ScriptUI Panels\MoGlyphAssets\Presets\Moglyph_CLONER_Linear.ffx";
        let Ok(bytes) = std::fs::read(path) else { return };
        let p = read(&bytes, [100.0; 2]).unwrap();
        let (_, st) = p.properties.iter().find(|(path, _)| path == "text/sourceText").expect("no Source Text");
        // MoGlyph's clones are characters its expression writes: one per Count.
        assert!(st.expr.as_ref().is_some_and(|e| format!("{e:?}").contains("chaine")), "{:?}", st.expr);
    }

    #[test]
    fn unused_animator_properties_are_left_out() {
        // shortcut: reads the installed MoGlyph Grid cloner preset, skipped elsewhere.
        let path = r"C:\Program Files\Adobe\Adobe After Effects 2027\Support Files\Scripts\ScriptUI Panels\MoGlyphAssets\Presets\Moglyph_CLONER_Grid.ffx";
        let Ok(bytes) = std::fs::read(path) else { return };
        let p = read(&bytes, [100.0; 2]).unwrap();
        let ids = |name: &str| -> Vec<String> {
            let a = p.animators.iter().find(|a| a.name.contains(name)).expect(name);
            a.sub("properties").map(|g| g.props().map(|q| q.match_id.clone()).collect()).unwrap_or_default()
        };
        // The spacing animator only adds Tracking (and Line Spacing); no Character Value.
        let spacing = ids("Grid spacing");
        assert!(spacing.contains(&"tracking".to_string()) && !spacing.contains(&"characterValue".to_string()), "{spacing:?}");
        assert!(!ids("CLONER Transform").contains(&"characterValue".to_string()));
    }

    #[test]
    fn a_3d_point_control_is_kept() {
        // shortcut: the preset Extrudalizer writes on its first run (copied by the tester), named by EFFECTCRAFT_TEST_EXTRUDALIZER_PRESET, skipped without.
        let Some(bytes) = std::env::var_os("EFFECTCRAFT_TEST_EXTRUDALIZER_PRESET").and_then(|p| std::fs::read(p).ok()) else { return };
        let p = read(&bytes, [100.0; 2]).unwrap();
        let fx = p.effects.first().expect("the Extrudalizer controls");
        let names: Vec<&str> = fx
            .children
            .iter()
            .filter_map(|n| match n {
                Node::Prop(p) => Some(p.name.as_str()),
                Node::Group(_) => None,
            })
            .collect();
        assert!(names.contains(&"Position"), "{names:?}");
    }
}
