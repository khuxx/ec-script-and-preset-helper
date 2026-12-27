# EC Script and Preset Helper (`ec-script-and-preset-helper`)

> [!WARNING]
> **Unofficial and early.** This is not part of [EffectCraft](https://github.com/storytold/effectcraft) and isn't
> supported by its maintainers or by any script or preset author. It needs EffectCraft changes that are
> **not merged yet**, see [What you need](#what-you-need). Please report problems in this repository's Issues.

Use **After Effects scripts** (`.jsx`, `.jsxbin`) and **animation presets** (`.ffx`) in EffectCraft.

**No scripts or presets are included.** This is only a helper: it connects EffectCraft with the scripts and presets you
already have, so you can use them there.

It is an external effect helper: a small program, `effectcraft-helper-script`, that EffectCraft starts next to
itself. EffectCraft reads no `.ffx` files; the helper turns one into an EffectCraft preset when you apply it.

- **Presets:** effects, keyframes, expressions, text animators, shapes, masks, layer styles, camera and light
  settings. Effects EffectCraft doesn't have stay as placeholders with their settings and draw nothing.
- **Scripts:** the helper makes a copy that EffectCraft can run, with After Effects' array maths and
  application name. Your own files are never changed.

## What you need

### Easiest: one version with everything

[**EffectCraft with OFX plugin, script and presets helper support**](https://github.com/khuxx/effectcraft-with-ofx-plugin-script-and-presets-helper-support) is an unofficial copy
of EffectCraft that already has all the pull requests below. Build that one, add this helper, and you need nothing else from this list.

### Or build it yourself: two pull requests to use the helper at all

The released EffectCraft can't use this helper yet. It needs these two:

| Pull request | Why |
|---|---|
| [#5157](https://github.com/storytold/effectcraft/pull/5157) | helpers can offer presets and buttons |
| [#5805](https://github.com/storytold/effectcraft/pull/5805) | a helper can answer with a whole preset |

Until both are merged, build EffectCraft from
[khuxx/effectcraft `fix-presets`](https://github.com/khuxx/effectcraft/tree/fix-presets), which has both.

### For everything else: the other pull requests

**You can use the helper without these, but not everything will work.** With only the two above, scripts and presets load and
many of them work. Others stop with an error, or run and look different from After Effects, because EffectCraft itself is missing
something they use. Each of these pull requests adds one of those missing parts.

An example from our test: with only the two above, all 107 presets we tried loaded, but 10 of them had expressions that failed.
With all of these, none did.

**Scripts**

| Pull request | What it adds | Without it |
|---|---|---|
| [#5763](https://github.com/storytold/effectcraft/pull/5763) | Properties have After Effects' names, order and units | a script doesn't find a property, or sets a wrong value (Drop Shadow's Opacity, for example) |
| [#5768](https://github.com/storytold/effectcraft/pull/5768) | Paint strokes and puppet pins are where After Effects has them | scripts can't read, move or animate strokes and pins |
| [#5769](https://github.com/storytold/effectcraft/pull/5769) | Viewer, menu command numbers, root folder, project XMP | scripts that use them stop or get a wrong answer |
| [#5770](https://github.com/storytold/effectcraft/pull/5770) | The older JavaScript (ExtendScript) these scripts are written in | some scripts stop with an error before they do anything |
| [#5772](https://github.com/storytold/effectcraft/pull/5772) | Trees, tabs, margins and sizes in script windows | some script windows don't open |
| [#5773](https://github.com/storytold/effectcraft/pull/5773) | File and folder paths, dates and renaming | scripts that save or load files or settings can stop or look in the wrong place |
| [#5775](https://github.com/storytold/effectcraft/pull/5775) | `system.callSystem`, only while the file and network access setting is on | scripts that run a system command stop |

**Presets and scripts**

| Pull request | What it adds | Without it |
|---|---|---|
| [#5759](https://github.com/storytold/effectcraft/pull/5759), [#5760](https://github.com/storytold/effectcraft/pull/5760) | More names and functions in expressions, and faster expressions | some expressions fail, so that setting doesn't move |
| [#5735](https://github.com/storytold/effectcraft/pull/5735) | Text animators and selectors as in After Effects | some text presets look or move differently |
| [#5741](https://github.com/storytold/effectcraft/pull/5741) | 16 built-in effects closer to After Effects | presets with noise, glow, blur, shadows and similar effects look different |
| [#5740](https://github.com/storytold/effectcraft/pull/5740) | Speed of the first and last automatic keyframe | some animations start or end too softly |
| [#5757](https://github.com/storytold/effectcraft/pull/5757) | Echo, CC Wide Time and Posterize Time work on an adjustment layer | these three do nothing there |
| [#5736](https://github.com/storytold/effectcraft/pull/5736) | Camera blur of the Advanced 3D renderer | depth of field looks different |
| [#5738](https://github.com/storytold/effectcraft/pull/5738) | Resizing a composition keeps the layers that show it in place | those layers move when a script resizes a composition |
| [#5774](https://github.com/storytold/effectcraft/pull/5774) | 3D parents, deselected keyframes, Tone, rig controls | a 2D layer can jump when it gets a 3D parent |

[#5761](https://github.com/storytold/effectcraft/pull/5761), [#5762](https://github.com/storytold/effectcraft/pull/5762) (shapes, text, lights and effect settings from After Effects files) are already inside the helper for presets. In
EffectCraft they do the same for `.aep` projects.

## Build and use

1. Go to [Releases](https://github.com/khuxx/ec-script-and-preset-helper/releases/latest), download the latest zip for your system and unzip it.
2. Close EffectCraft and start the install file in it:

   | System | Start | It goes to |
   |---|---|---|
   | Windows | double-click `install.cmd` | `%APPDATA%\EffectCraft\helpers` |
   | macOS | double-click `install.command` | `~/Library/Application Support/EffectCraft/helpers` |
   | Linux | run `./install.sh` | `~/.config/effectcraft/helpers` |

   Or do it by hand: make that folder and move `effectcraft-helper-script` into it. A folder called `helpers` next to the
   EffectCraft program works too, for example in Program Files.
3. In EffectCraft choose **Effect ▸ Scan for Effect Helpers**. Then add **Script and Preset Helper ▸ Search for Scripts
   and Presets** from the Effect menu to a layer and press **Search**. Scripts then show up under **File ▸ Scripts** and
   in the **Window** menu, presets in **Effects & Presets**.

It looks in After Effects' own script and preset folders and in Program Files. To add a folder or a script, use
**Effect ▸ Load Plug-ins Through Helper…**, then press **Search** again.

To build it yourself: install [Rust](https://rustup.rs) and run `cargo build --release` in this folder. EffectCraft's own crates
come from [khuxx/effectcraft `script-helper-base`](https://github.com/khuxx/effectcraft/tree/script-helper-base).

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
- "Work" means it ran without an error and the result was checked and looks right. 778 of the 1,142 presets were
  tested and compared with After Effects, by their settings or their pictures.

Every name: [docs/TESTED.md](docs/TESTED.md). The tracker with the before and after pictures and the reason for each result:
[docs/tracker.html](docs/tracker.html) (19 MB, download it and open it in a browser).

## Speed next to After Effects

The same Duik tools on the same test scene in After Effects 2027 and in EffectCraft:

| Duik tool | After Effects | EffectCraft | |
|---|---|---|---|
| Copy keyframes | 0.25 s | 0.06 s | faster |
| Snap keyframes | 0.03 s | 0.01 s | faster |
| Replace thisComp by comp name | 0.71 s | 0.15 s | faster |
| Replace layer name by thisLayer | 0.58 s | 0.16 s | faster |
| Bake expressions, smart | 0.98 s | 0.38 s | faster |
| Bake expressions, all frames | 1.18 s | 0.58 s | faster |
| Make an arm | 0.86 s | 0.13 s | faster |
| Auto-rig the arm | 3.07 s | 2.04 s | faster |
| Fake camera | 0.52 s | 0.14 s | faster |
| IK, two-layer + one-layer | 4.16 s | 4.03 s | same |
| IK, one-layer + two-layer | 1.23 s | 3.05 s | slower |
| Clean Keyframes, default | 0.92 s | 1.24 s | slower |
| Clean Keyframes, Bounce | 0.29 s | 1.24 s | slower |
| Clean Keyframes, no simulation | 0.17 s | 0.89 s | slower |

Small steps inside a script:

| Step | After Effects | EffectCraft |
|---|---|---|
| Read a layer's name | 0.002 ms | 0.024 ms |
| Read a value | 0.006 ms | 0.062 ms |
| Read a key | 0.008 ms | 0.046 ms |
| Find a property | 0.018 ms | 0.092 ms |
| Set a value | 0.22 ms | 0.27 ms |
| Set a key | 0.34 ms | 0.25 ms |
| Add and remove a layer | 10.9 ms | 0.4 ms |

Reading is slower in EffectCraft, but only scripts that read thousands of values show it.

### Timed in EffectCraft only

| What | Timed | Usual time | Slowest |
|---|---|---|---|
| Particle builder presets | 330 | 0.2 s | 0.3 s |
| All other presets | 638 | 0.3 s | 4.9 s |
| Duik and DuESF presets | 110 | 0.2 s | 0.3 s |
| MoGlyph presets | 64 | 0.8 s | 0.9 s |
| Scripts, without Duik | 226 | under 0.1 s | 0.3 s |
| Small Duik scripts, loading Duik included | 9 | 1 s | 1.1 s |
| Duik's other buttons and settings | about 1,030 | 0.1 s | 26 s (baking the expressions of all compositions) |

A preset's time is the average of a group of 14, with all its test pictures. The single times are in the tracker.

## Limits

- Used and checked with EffectCraft on Windows 11 only. The macOS and Linux downloads pass the helper's own tests, no more.
- Linux has no After Effects, so add your script and preset folders yourself (see above).
- The programs aren't signed, so Windows or macOS may ask before starting them the first time.
- Not every script works. Scripts can use parts of After Effects that EffectCraft doesn't have.
- A preset that needs a plug-in only draws if EffectCraft has that plug-in.
- Scripts are programs. Only run the ones you trust.

## Licence

MIT or Apache-2.0, at your choice. Other people's work in it: [ATTRIBUTION.md](ATTRIBUTION.md).
Built by [@khuxx](https://github.com/khuxx), mostly written with Claude Code.

After Effects is a trademark of Adobe Inc. This project has no connection to Adobe.
