#!/bin/sh
# Finds the installed game via Steam and decompiles its C# into decompile/out/.
#   decompile/decompile.sh [path/to/Managed]
set -eu
cd "$(dirname "$0")"

# every Steam library (libraryfolders.vdf) on macOS, Linux (native + flatpak), Windows (Git Bash)
find_managed() {
  for steam in "$HOME/Library/Application Support/Steam" "$HOME/.steam/steam" "$HOME/.local/share/Steam" \
      "$HOME/.var/app/com.valvesoftware.Steam/.local/share/Steam" "/c/Program Files (x86)/Steam"; do
    vdf="$steam/steamapps/libraryfolders.vdf"
    if [ -f "$vdf" ]; then
      { echo "$steam"; sed -n 's/^[[:space:]]*"path"[[:space:]]*"\(.*\)"/\1/p' "$vdf" | sed 's/\\\\/\//g'; } |
      while IFS= read -r lib; do
        for m in "$lib/steamapps/common/BongoCat/BongoCat.app/Contents/Resources/Data/Managed" \
            "$lib"/steamapps/common/BongoCat/*_Data/Managed; do
          if [ -f "$m/Assembly-CSharp.dll" ]; then echo "$m"; fi
        done
      done
    fi
  done
}

MANAGED=${1:-$(find_managed | head -n 1)}
if [ -z "$MANAGED" ] || [ ! -f "$MANAGED/Assembly-CSharp.dll" ]; then
  echo "game not found. Install Bongo Cat via Steam, or pass its Managed folder: $0 path/to/Managed" >&2; exit 1
fi
command -v docker >/dev/null || { echo "needs Docker: https://docs.docker.com/get-docker/" >&2; exit 1; }
echo "decompiling $MANAGED"
mkdir -p out
MANAGED="$MANAGED" UID_GID="$(id -u):$(id -g)" docker compose run --rm --build decompile
echo "decompiled to $(pwd)/out"
