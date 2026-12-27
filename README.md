# EC Script and Preset Helper (`ec-script-and-preset-helper`)

> [!WARNING]
> **Unofficial and early.** This is not part of [EffectCraft](https://github.com/storytold/effectcraft) and isn't
> supported by its maintainers or by any script or preset author. It needs EffectCraft changes that are
> **not merged yet**, see [What you need](#what-you-need). Please report problems in this repository's Issues.

Use **After Effects scripts** (`.jsx`, `.jsxbin`) and **animation presets** (`.ffx`) in EffectCraft.

It is an external effect helper: a small program, `effectcraft-helper-script`, that EffectCraft starts next to
itself. EffectCraft reads no `.ffx` files; the helper turns one into an EffectCraft preset when you apply it.

- **Presets:** effects, keyframes, expressions, text animators, shapes, masks, layer styles, camera and light
  settings. Effects EffectCraft doesn't have stay as placeholders with their settings and draw nothing.
- **Scripts:** the helper makes a copy that EffectCraft can run, with After Effects' array maths and
  application name. Your own files are never changed.

## What you need

The released EffectCraft can't use this helper yet. It needs these two pull requests:

| Pull request | Why |
|---|---|
| [#5157](https://github.com/storytold/effectcraft/pull/5157) | helpers can offer presets and buttons |
| [#5805](https://github.com/storytold/effectcraft/pull/5805) | a helper can answer with a whole preset |

Until both are merged, build EffectCraft from
[khuxx/effectcraft `fix-presets`](https://github.com/khuxx/effectcraft/tree/fix-presets), which has both.

These make more scripts and presets work as in After Effects. The helper runs without them:

| Pull request | What it adds |
|---|---|
| [#5763](https://github.com/storytold/effectcraft/pull/5763) | names, order and units of properties in scripts |
| [#5768](https://github.com/storytold/effectcraft/pull/5768) | paint strokes and puppet pins in scripts |
| [#5769](https://github.com/storytold/effectcraft/pull/5769) | viewer, menu numbers, root folder, project XMP |
| [#5770](https://github.com/storytold/effectcraft/pull/5770) | the older JavaScript these scripts are written in |
| [#5772](https://github.com/storytold/effectcraft/pull/5772) | trees, tabs, margins and sizes in script windows |
| [#5773](https://github.com/storytold/effectcraft/pull/5773) | file and folder paths, dates, renaming |
| [#5775](https://github.com/storytold/effectcraft/pull/5775) | `system.callSystem`, behind the file and network access setting |
| [#5759](https://github.com/storytold/effectcraft/pull/5759), [#5760](https://github.com/storytold/effectcraft/pull/5760) | names, functions and remembered values in expressions |
| [#5761](https://github.com/storytold/effectcraft/pull/5761), [#5762](https://github.com/storytold/effectcraft/pull/5762) | shapes, text, light and effect settings from After Effects files |
| [#5735](https://github.com/storytold/effectcraft/pull/5735), [#5741](https://github.com/storytold/effectcraft/pull/5741) | text animators and built-in effects closer to After Effects |

## Build and use

1. Install [Rust](https://rustup.rs), then run `cargo build --release` in this folder.
   EffectCraft's own crates come from [khuxx/effectcraft `script-helper-base`](https://github.com/khuxx/effectcraft/tree/script-helper-base).
2. Put `effectcraft-helper-script` in a folder called `helpers` next to EffectCraft. More places:
   [external helpers](https://github.com/khuxx/effectcraft/blob/fix-presets/docs/external-helpers.md).
3. In EffectCraft choose **Effect ▸ Scan for Effect Helpers**. Then add **Script and Preset Helper ▸ Search for Scripts
   and Presets** from the Effect menu to a layer and press **Search**. Scripts then show up under **File ▸ Scripts** and
   in the **Window** menu, presets in **Effects & Presets**.

It looks in After Effects' own script and preset folders and in Program Files. To add a folder or a script, use
**Effect ▸ Load Plug-ins Through Helper…**, then press **Search** again.

To convert one script by hand: `effectcraft-helper-script prepare "My Script.jsx"`.

## What was tested

Tested on 25 December 2026 on Windows 11, with our own test builds of EffectCraft and this helper that have the changes above.
The published helper was then compared with them on 127 of these presets: same pictures.

| | Tested | Work | The others |
|---|---|---|---|
| Presets (`.ffx`) | 968 | 968 | |
| Presets that belong to scripts (Duik, DuESF, MoGlyph FX) | 174 | 174 | |
| Scripts (`.jsx`, `.jsxbin`) | 264 | 251 | 7 work in part, 3 fail in After Effects too, 2 are partly tested, 1 needs another plug-in |
| Buttons, settings and windows inside those scripts | 2,051 | 2,028 | mistakes in the script itself, needs an After Effects template, or not tested (licence and update buttons) |

- **Presets:** After Effects' own (text, shapes, backgrounds, transitions, behaviors, image effects), 330 from Particle builder, and a few other packs.
- **Scripts:** Duik Angela and its panels, MoGlyph FX, AFPHairRig, Ease and Wizz, Curva, MapCtrl, 2D Physics Sim, After Effects' own scripts,
  167 by kyletmartinez, 35 ivg-scripts, 6 by VictoriaShelest.
- "Work" means it ran without an error and the result was checked and looks right. At least 512 of the 1,142 presets were
  judged from their pictures only, not next to After Effects.

Every name: [docs/TESTED.md](docs/TESTED.md). The tracker with the before and after pictures and the reason for each result:
[docs/tracker.html](docs/tracker.html) (19 MB, download it and open it in a browser).

## Limits

- Windows 11 only so far. The standard folders are the Windows ones.
- Not every script works. Scripts can use parts of After Effects that EffectCraft doesn't have.
- A preset that needs a plug-in only draws if EffectCraft has that plug-in.
- Compiled scripts (`.jsxbin`) are decoded to make the copy. Only use this on scripts whose licence allows it.
- Scripts are programs. Only run the ones you trust.

## Licence

MIT or Apache-2.0, at your choice. Other people's work in it: [ATTRIBUTION.md](ATTRIBUTION.md).

After Effects is a trademark of Adobe Inc. This project has no connection to Adobe.
