#!/bin/sh
# Puts the helper into EffectCraft's settings folder (macOS and Linux). No administrator rights needed.
set -e
name=effectcraft-helper-script
from=$(cd "$(dirname "$0")" && pwd)
if [ -n "$EFFECTCRAFT_CONFIG_DIR" ]; then to=$EFFECTCRAFT_CONFIG_DIR/helpers
elif [ "$(uname)" = Darwin ]; then to="$HOME/Library/Application Support/EffectCraft/helpers"
else to=${XDG_CONFIG_HOME:-$HOME/.config}/effectcraft/helpers; fi
[ -f "$from/$name" ] || { echo "$name is not in this folder. Unpack the whole download first."; exit 1; }
mkdir -p "$to"
# Through a new file: a helper that is running keeps its old one.
cp "$from/$name" "$to/.$name.new"
chmod 755 "$to/.$name.new"
mv -f "$to/.$name.new" "$to/$name"
echo "Installed in $to"
echo "Now start EffectCraft and choose Effect > Scan for Effect Helpers."
