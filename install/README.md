# EC Script and Preset Helper: how to install

Unofficial. It lets EffectCraft open After Effects scripts (.jsx, .jsxbin) and presets (.ffx).
It needs an EffectCraft that has the pull requests #5157 and #5805. The normal EffectCraft can't use it yet.

First unzip the whole download and close EffectCraft. Then choose one way.

## Way 1: run the installer

- Windows: double-click install.cmd
- macOS: double-click install.command
- Linux: open a terminal in this folder and run ./install.sh

An older version of the helper is replaced. Your settings stay.

## Way 2: move or paste the file yourself

Move the file effectcraft-helper-script (on Windows effectcraft-helper-script.exe) into this folder. Make the folder if it isn't there.

- Windows: %APPDATA%\EffectCraft\helpers (paste this into the address bar of the file explorer, without \helpers if it isn't there yet)
- macOS: ~/Library/Application Support/EffectCraft/helpers
- Linux: ~/.config/effectcraft/helpers

A folder called helpers next to the EffectCraft program works too, for example in Program Files.

## Then, in EffectCraft

1. Choose Effect > Scan for Effect Helpers.
2. Add Script and Preset Helper > Search for Scripts and Presets from the Effect menu to a layer.
3. Press Search. Scripts show up under File > Scripts and in the Window menu, presets in Effects & Presets.

## Good to know

- The helper isn't signed, so Windows or macOS may ask before starting it the first time.
- It was used and checked with EffectCraft on Windows 11. The macOS and Linux versions only passed the helper's own tests.
- SHA256SUMS.txt on the Releases page has a checksum for each zip, to check that your download is complete and unchanged.

More: https://github.com/khuxx/ec-script-and-preset-helper
