//! Effects EffectCraft has but its `.aep` importer has no table row for: they arrive as
//! placeholders that hold every setting and draw nothing. Here such a placeholder becomes
//! EffectCraft's effect of the same name, setting by setting, also by name (the names come from the
//! preset file). Numbers are taken as they are, so a setting EffectCraft measures differently
//! would be off: compare new ones with After Effects.

use std::collections::BTreeMap;

use effectcraft_effects::{EffectSpec, instantiate};
use effectcraft_keyframe::Value;
use effectcraft_project::{Node, ParamUi, PropGroup, Property, build::Ids};

/// Effects whose match name is not their name.
const ALIASES: [(&str, &str); 12] = [
    ("ADBE Scribble Fill", "Scribble"),
    ("ADBE AudSpect", "Audio Spectrum"),
    ("CS Composite", "Source Composite"),
    ("ADBE Lightning 2", "Advanced Lightning"),
    ("ADBE Tile", "Motion Tile"),
    ("ADBE Fast Blur", "Gaussian Blur"),
    ("ADBE Difference", "Time Difference"),
    ("APC CardWipeCam", "Card Wipe"),
    ("ADBE Compander", "HDR Compander"),
    ("Keylight 906", "Screen Color Key"),
    ("ADBE Spill2", "Advanced Spill Suppressor"),
    ("ADBE AIF Perlin Noise 3D", "Turbulent Noise"),
];

/// Settings EffectCraft names differently (CC Ball Action, CC Composite, Camera Lens Blur, Reverb, Noise).
const SETTINGS: [(&str, &str); 9] = [
    ("Transfer Mode", "Composite Original"),
    ("Edge Behavior", "Repeat Edge Pixels"),
    ("Reverb Time (ms)", "Reverb Time (milliseconds)"),
    ("Instability State", "Scatter Motion"),
    ("Noise Type", "Use Color Noise"),
    ("Clipping", "Clip Result Values"),
    // Ones whose label changes with a menu: Cell Pattern's, Advanced Lightning's and Noise Alpha's.
    ("Contextual Slider", "Contrast"),
    ("Contextual Control", "Direction"),
    ("Contextual Control", "Random Seed"),
];

/// Settings EffectCraft measures from another end: `(match name, setting, factor, added)`.
/// Keylight's crops are places from 0 to 100, EffectCraft's how much goes from that side; no extra
/// contrast is 0 in After Effects' Key Cleaner and 100 here. Vegas' Threshold runs to 255 there.
const MEASURES: [(&str, &str, f64, f64); 4] = [
    ("APC Vegas", "Threshold", 100.0 / 255.0, 0.0),
    ("Keylight 906", "Right", -1.0, 100.0),
    ("Keylight 906", "Bottom", -1.0, 100.0),
    ("ADBE KeyCleaner", "Alpha Contrast", 1.0, 100.0),
];

/// Calculations' settings as After Effects numbers them; EffectCraft has them in another order and no groups.
const CALCULATIONS: [&str; 13] = [
    "",
    "Input Channel",
    "Invert Input",
    "",
    "",
    "Second Layer",
    "Second Layer Channel",
    "Second Layer Opacity",
    "Invert Second Layer",
    "Stretch Second Layer to Fit",
    "",
    "Blending Mode",
    "Preserve Transparency",
];

/// Letters and digits only, lower case: `# of Copies` and `Of copies` differ, `Wave-Type` and `wave type` don't.
fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The effect named like match name `m`: without the maker's prefix, then without a version digit.
/// The name After Effects gives the effect with this match name: EffectCraft's, but for the CC ones, which it renamed.
pub fn title(m: &str) -> Option<&str> {
    spec_of(m).map(|s| if m.starts_with("CC ") { m } else { s.name })
}

/// After Effects' starting values that differ from EffectCraft's, for effects saved without them:
/// match name, setting, value. Of the effects seen saved that way.
const DEFAULTS: [(&str, &str, Value); 11] = [
    // The layer itself (as `OWN_LAYER`).
    ("APC CardWipeCam", "Back Layer", Value::Layer(Some(u64::MAX))),
    ("APC CardWipeCam", "Gradient Layer", Value::Layer(Some(u64::MAX))),
    ("APC CardWipeCam", "Rows", Value::Scalar(9.0)),
    ("APC CardWipeCam", "Columns", Value::Scalar(12.0)),
    ("APC CardWipeCam", "Auto Focal Length", Value::Bool(false)),
    ("APC CardWipeCam", "Highlight Sharpness", Value::Scalar(10.0)),
    ("CC Light Sweep", "Shape", Value::Enum(2)),
    ("CC Light Sweep", "Sweep Intensity", Value::Scalar(25.0)),
    ("CC Light Sweep", "Edge Intensity", Value::Scalar(50.0)),
    ("CC Light Sweep", "Edge Thickness", Value::Scalar(4.0)),
    ("CC Light Sweep", "Light Color", Value::Color([1.0, 0.98, 0.941, 1.0])),
];

/// Sets [`DEFAULTS`] in `g`, except the settings the preset saved (`kept`, by name).
pub fn defaults(g: &mut PropGroup, match_name: &str, kept: &[String]) {
    let mut to = vec![];
    props(g, &mut to);
    for p in to {
        if let Some((.., v)) = DEFAULTS.iter().find(|(m, n, _)| *m == match_name && *n == p.name && !kept.contains(&p.name))
            && std::mem::discriminant(v) == std::mem::discriminant(&p.value)
        {
            p.value = v.clone();
        }
    }
}

fn spec_of(m: &str) -> Option<&'static EffectSpec> {
    let named = |n: &str| effectcraft_effects::all().into_iter().find(|s| plain(s.name) == plain(n));
    if let Some((_, n)) = ALIASES.iter().find(|a| a.0 == m) {
        return named(n);
    }
    let name = ["ADBE Aud ", "ADBE ", "APC ", "CS "].iter().find_map(|p| m.strip_prefix(p)).unwrap_or(m);
    // EffectCraft knows the old names of the effects it renamed (`CC Kaleida` is its Kaleidoscope).
    named(name).or_else(|| effectcraft_effects::lookup(m)).or_else(|| named(name.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ')))
}

/// The settings of a group, with those in its twirl-down groups.
pub fn props<'a>(g: &'a mut PropGroup, out: &mut Vec<&'a mut Property>) {
    for c in &mut g.children {
        match c {
            Node::Prop(p) => out.push(p),
            Node::Group(g) => props(g, out),
        }
    }
}

/// `from`'s value, keys and expression put on `to`, or `false` when they hold different kinds of value.
///
/// `unit`: the file says it runs from 0 to 1 (the importer gives older sliders no range).
/// `effect`: its match name.
fn carry(effect: &str, from: &Property, to: &mut Property, unit: bool) -> bool {
    // A slider of 0 to 1 here that EffectCraft shows as a percentage.
    let unit = unit || matches!(from.ui, ParamUi::Slider { max, .. } if max <= 1.0);
    let hundred = match to.ui {
        ParamUi::Percent => true,
        ParamUi::Slider { max, .. } => max >= 100.0,
        _ => false,
    };
    let (k, add) = MEASURES.iter().find(|m| m.0 == effect && m.1 == from.name).map_or((if unit && hundred { 100.0 } else { 1.0 }, 0.0), |m| (m.2, m.3));
    // Popup items by name; without names in the file, by place when there are as many.
    // Shift Channels' four have the same items in the same order, and one more at the end here
    // (the "Alpha From Lightness" preset takes the 7th, Lightness).
    let in_order = |a: usize, b: usize| a == b || (from.name.starts_with("Take ") && a < b);
    let item = |i: u32| -> Option<u32> {
        let (ParamUi::Popup { options: a }, ParamUi::Popup { options: b }) = (&from.ui, &to.ui) else { return None };
        let name = a.get(usize::try_from(i).ok()?)?;
        // The Classic modes differ from today's only in how they treat transparency; Channel Combiner's `Lightness` is `Lightness Only` here.
        let at = b
            .iter()
            .position(|o| plain(o) == plain(name) || plain(o) == plain(name) + "only")
            .or_else(|| name.strip_prefix("Classic ").and_then(|n| b.iter().position(|o| plain(o) == plain(n))))
            .or_else(|| in_order(a.len(), b.len()).then(|| usize::try_from(i).ok()).flatten())?;
        u32::try_from(at).ok()
    };
    let conv = |v: &Value| -> Option<Value> {
        Some(match (v, &to.value) {
            (Value::Scalar(x), Value::Scalar(_)) => Value::Scalar(x * k + add),
            (Value::Enum(i), Value::Enum(_)) => Value::Enum(item(*i)?),
            (Value::Bool(_), Value::Bool(_))
            | (Value::Color(_), Value::Color(_))
            | (Value::Vec2(_), Value::Vec2(_))
            | (Value::Vec3(_), Value::Vec3(_))
            | (Value::Layer(_), Value::Layer(_)) => v.clone(),
            _ => return None,
        })
    };
    let Some(value) = conv(&from.value) else { return false };
    let mut keys = from.keys.clone();
    for key in &mut keys {
        let Some(v) = conv(&key.value) else { return false };
        key.value = v;
        for e in key.in_ease.iter_mut().chain(&mut key.out_ease) {
            e.speed *= k;
        }
    }
    (to.value, to.keys, to.expr) = (value, keys, from.expr.clone());
    true
}

/// EffectCraft's own effect for placeholder `g`, with the names of the settings that found no
/// place; `None` when there is no effect of that name, or fewer than half its settings match
/// (another effect that happens to share the name).
///
/// `units` are the match names of the settings that run from 0 to 1.
pub fn by_name(g: &PropGroup, match_name: &str, size: [f64; 2], units: &[String]) -> Option<(PropGroup, Vec<String>)> {
    let spec = spec_of(match_name)?;
    let mut made = instantiate(spec, &mut Ids(&mut 0), &g.name, size);
    (made.enabled, made.label) = (g.enabled, g.label);
    let mut source = g.clone();
    let mut from = vec![];
    props(&mut source, &mut from);
    // Hidden and nameless ones are the places of group ends and buttons.
    from.retain(|p| !matches!(p.ui, ParamUi::Hidden | ParamUi::Button) && !plain(&p.name).is_empty());
    let mut to = vec![];
    props(&mut made, &mut to);
    // A name used twice (Position in two groups) goes to the same-numbered one.
    let (mut seen, mut lost) = (BTreeMap::<String, usize>::new(), vec![]);
    for p in &from {
        let name = plain(&p.name);
        let nth = seen.entry(name.clone()).or_default();
        // EffectCraft writes some as `Segments: Length`; a few settings have another name.
        let other: Vec<String> = SETTINGS.iter().filter(|a| plain(a.0) == name).map(|a| plain(a.1)).collect();
        let same = |t: &str| plain(t) == name || t.split_once(": ").is_some_and(|(_, t)| plain(t) == name) || other.contains(&plain(t));
        let hit = to.iter_mut().filter(|t| same(&t.name)).nth(*nth);
        *nth += 1;
        if !hit.is_some_and(|t| carry(match_name, p, t, units.contains(&p.match_id))) {
            let value = match (&p.value, &p.ui) {
                (Value::Enum(i), ParamUi::Popup { options }) => usize::try_from(*i).ok().and_then(|i| options.get(i)).cloned().unwrap_or_default(),
                (v, _) => format!("{v:?}"),
            };
            lost.push(format!("{} = {value}", p.name));
        }
    }
    drop(to);
    (lost.len() * 2 <= from.len()).then_some((made, lost))
}

/// `effect("Name")(13)` with the setting's name for the number, in effects with twirl-downs:
/// After Effects numbers their start and end like settings, EffectCraft does not.
pub fn numbers_to_names(effects: &[PropGroup], text: &str) -> String {
    let mut text = text.to_string();
    for g in effects {
        let mut flat = vec![];
        if matches!(&g.kind, effectcraft_project::GroupKind::Effect { effect } if effect == "ec.channel.calculations") {
            flat.extend(CALCULATIONS.map(|n| (!n.is_empty()).then(|| n.to_string())));
        } else {
            numbered(g, &mut flat);
        }
        if flat.iter().all(Option::is_some) {
            continue;
        }
        for q in ['"', '\''] {
            let call = format!("effect({q}{}{q})(", g.name);
            let mut at = 0;
            while let Some(i) = text.get(at..).and_then(|t| t.find(&call)) {
                at += i + call.len();
                let digits: String = text.get(at..).unwrap_or_default().chars().take_while(char::is_ascii_digit).collect();
                let end = at + digits.len();
                let name = digits.parse::<usize>().ok().and_then(|n| flat.get(n.checked_sub(1)?)?.clone());
                if let Some(name) = name.filter(|_| text.get(end..).is_some_and(|t| t.starts_with(')'))) {
                    text.replace_range(at..end, &format!("{name:?}"));
                }
            }
        }
    }
    text
}

/// `text` with the match names of effect `m` and its settings (`g`, as saved) as their names, which
/// is how EffectCraft's own effect answers.
pub fn match_names_to_names(m: &str, g: &PropGroup, text: &str) -> String {
    let mut g = g.clone();
    let name = g.name.clone();
    let mut all = vec![];
    props(&mut g, &mut all);
    let settings = all.iter().filter(|p| !p.name.is_empty()).map(|p| (p.match_id.as_str(), p.name.as_str()));
    settings.chain([(m, name.as_str())]).fold(text.to_string(), |t, (from, to)| t.replace(&format!("(\"{from}\")"), &format!("({to:?})")))
}

/// `g`'s children as After Effects numbers them: without the hidden companions of layer settings.
fn ae_params(g: &PropGroup) -> impl Iterator<Item = &Node> {
    let hidden =
        |p: &Property| p.ui == ParamUi::Hidden && g.props().any(|l| l.ui == ParamUi::Layer && effectcraft_effects::layer_source_id(&l.match_id) == p.match_id);
    g.children.iter().filter(move |n| !matches!(n, Node::Prop(p) if hidden(p)))
}

fn numbered(g: &PropGroup, out: &mut Vec<Option<String>>) {
    for n in ae_params(g) {
        match n {
            Node::Prop(p) => out.push(Some(p.name.clone())),
            Node::Group(g) => {
                out.push(None);
                numbered(g, out);
                out.push(None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_placeholder_becomes_the_effect_of_its_name() {
        let mut n = 0;
        let mut ids = Ids(&mut n);
        let mut g = ids.group("ADBE Mosaic", "Blocks");
        for (name, v) in [("Horizontal Blocks", Value::Scalar(7.0)), ("Vertical Blocks", Value::Scalar(3.0)), ("Unknown", Value::Scalar(1.0))] {
            g.children.push(Property::new(ids.alloc(), name, name, v).into());
        }
        let (mut made, lost) = by_name(&g, "ADBE Mosaic", [100.0; 2], &[]).unwrap();
        assert_eq!((made.name.as_str(), lost), ("Blocks", vec!["Unknown = Scalar(1.0)".to_string()]));
        let mut all = vec![];
        props(&mut made, &mut all);
        assert!(all.iter().any(|p| p.name == "Horizontal Blocks" && p.value == Value::Scalar(7.0)));
        // Another effect's settings under this name: left as it was. No such effect: likewise.
        for p in &mut g.children {
            if let Node::Prop(p) = p {
                p.name.push_str(" of something else");
            }
        }
        assert!(by_name(&g, "ADBE Mosaic", [100.0; 2], &[]).is_none());
        assert!(by_name(&g, "XYZ Nothing Like This", [100.0; 2], &[]).is_none());
    }

    #[test]
    fn settings_measured_from_another_end_are_converted() {
        let made = |m: &str, name: &str, others: &[&str], v: f64| {
            let mut n = 0;
            let mut ids = Ids(&mut n);
            let mut g = ids.group(m, "K");
            for (name, v) in others.iter().map(|o| (*o, 0.0)).chain([(name, v)]) {
                g.children.push(Property::new(ids.alloc(), name, name, Value::Scalar(v)).into());
            }
            let (mut made, lost) = by_name(&g, m, [100.0; 2], &[]).unwrap();
            assert!(lost.is_empty(), "{lost:?}");
            let mut all = vec![];
            props(&mut made, &mut all);
            all.iter().find(|p| p.name == name || p.name.ends_with(&format!(": {name}"))).unwrap().value.clone()
        };
        assert_eq!(made("Keylight 906", "Right", &["Left"], 100.0), Value::Scalar(0.0), "the right edge: nothing cut");
        assert_eq!(made("Keylight 906", "Left", &["Top"], 10.0), Value::Scalar(10.0));
        assert_eq!(made("ADBE KeyCleaner", "Alpha Contrast", &["Strength"], 0.0), Value::Scalar(100.0), "no extra contrast");
        assert_eq!(made("APC Vegas", "Threshold", &["Tolerance"], 255.0), Value::Scalar(100.0), "of 255");
    }

    #[test]
    fn match_names_in_an_expression_become_names() {
        let mut n = 0;
        let mut ids = Ids(&mut n);
        let mut g = ids.group("Keylight 906", "(Keylight (1.2))");
        g.children.push(Property::new(ids.alloc(), "Keylight 906-0004", "Screen Colour", Value::Scalar(0.0)).into());
        let t = match_names_to_names("Keylight 906", &g, "var k = effect(\"Keylight 906\"); k(\"Keylight 906-0004\").value");
        assert_eq!(t, "var k = effect(\"(Keylight (1.2))\"); k(\"Screen Colour\").value");
    }

    #[test]
    fn every_alias_names_an_effect() {
        for (m, n) in ALIASES {
            assert!(spec_of(m).is_some(), "{m}: no effect named {n}");
        }
    }

    #[test]
    fn a_numbered_setting_gets_its_name() {
        let spec = effectcraft_effects::find("ec.noise.fractal").unwrap();
        let mut next = 0;
        let g = effectcraft_effects::instantiate(spec, &mut effectcraft_project::build::Ids(&mut next), "(Fractal Noise)", [100.0; 2]);
        let t = |s: &str| numbers_to_names(std::slice::from_ref(&g), s);
        assert_eq!(
            t("effect(\"(Fractal Noise)\")(13) + effect('(Fractal Noise)')(24)"),
            "effect(\"(Fractal Noise)\")(\"Offset Turbulence\") + effect('(Fractal Noise)')(\"Evolution\")"
        );
        assert_eq!(t("effect(\"Other\")(13)"), "effect(\"Other\")(13)");
    }
}
