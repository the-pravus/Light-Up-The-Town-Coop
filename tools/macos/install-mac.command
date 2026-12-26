#!/usr/bin/env bash
set -euo pipefail

# Light Up The Town Co-op Mod (LUTT-Coop v1.2.0) - macOS Compatibility Helper
# CrossOver / Whisky / Kegworks / GPTK compatibility helper.
# This is NOT a native Mac port, and this script is untested on physical Mac hardware.

EXPECTED_EXE_SHA256="961dc5b66f0c727fc080dc4c24acbe4e25ea232e184aa45d4fd08f9e70a1029c"
EXPECTED_EDITION="coop"
MOD_VERSION="1.2.0"
GAME_EXE_REL="LightUpTheTown/Binaries/Win64/LightUpTheTown-Win64-Shipping.exe"
PROXY_DLL_REL="LightUpTheTown/Binaries/Win64/winhttp.dll"
PREV_EDITION_BAK="winhttp.dll.prev_edition.bak"
THIRDPARTY_BAK="winhttp.dll.thirdparty.bak"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

GAME_DIR=""
DLL_SRC=""
WRITE_D3DMETAL=0
FORCE=0
UNINSTALL=0

usage() {
  cat <<'EOF'
Light Up The Town Co-op Mod (LUTT-Coop v1.2.0) - macOS Helper
CrossOver / Whisky / Kegworks / GPTK compatibility helper
(not a native Mac port; untested on physical Mac hardware).

Usage:
  ./install-mac.command [OPTIONS]

Options:
  --game-dir <DIR>   Path to "Light Up The Town" inside a Wine bottle
  --dll <FILE>       Path to winhttp.dll (defaults to nearby release copy)
  --d3dmetal         Write preset = "D3DMetalMac" into Saved/CoopMod/qol.toml
  --force            Skip confirmation for untested EXE hash or other LUTT edition
  --uninstall        Remove winhttp.dll and restore any saved backup
  --help             Show this help text
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --game-dir) GAME_DIR="${2:-}"; shift 2 ;;
    --dll) DLL_SRC="${2:-}"; shift 2 ;;
    --d3dmetal) WRITE_D3DMETAL=1; shift ;;
    --force) FORCE=1; shift ;;
    --uninstall) UNINSTALL=1; shift ;;
    --help|-h) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

echo "=================================================================="
echo "  LUTT-Coop v${MOD_VERSION} - macOS Helper"
echo "  CrossOver / Whisky / Kegworks / GPTK compatibility helper"
echo "  NOTE: Not a native Mac port. Untested on physical Mac hardware."
echo "=================================================================="
echo ""

resolve_game_dir() {
  local cand="$1"
  local cur="$cand"
  if [[ -f "$cur" ]]; then
    cur="$(dirname "$cur")"
  fi
  for _ in 0 1 2 3 4; do
    if [[ -f "$cur/$GAME_EXE_REL" ]]; then
      echo "$cur"
      return 0
    fi
    local parent
    parent="$(dirname "$cur")"
    [[ "$parent" == "$cur" ]] && break
    cur="$parent"
  done
  return 1
}

scan_bottles() {
  local roots=(
    "$HOME/Library/Application Support/CrossOver/Bottles"
    "$HOME/Library/Containers/com.isaacmarovitz.Whisky/Bottles"
    "$HOME/Library/Application Support/Kegworks"
    "$HOME/Library/Application Support/Wineskin/Wrapper"
    "$HOME/.wine"
  )
  local r found
  for r in "${roots[@]}"; do
    [[ -d "$r" ]] || continue
    found="$(find "$r" -maxdepth 9 -type f -name "LightUpTheTown-Win64-Shipping.exe" 2>/dev/null | head -n 1 || true)"
    if [[ -n "$found" ]]; then
      resolve_game_dir "$found" && return 0
    fi
  done
  return 1
}

find_bottle_prefix() {
  local cur="$1"
  for _ in 0 1 2 3 4 5 6 7 8; do
    if [[ -f "$cur/user.reg" && -d "$cur/drive_c" ]]; then
      echo "$cur"
      return 0
    fi
    local parent
    parent="$(dirname "$cur")"
    [[ "$parent" == "$cur" ]] && break
    cur="$parent"
  done
  return 1
}

detect_marker() {
  local dll="$1"
  if [[ ! -f "$dll" ]]; then
    echo "none"
    return 0
  fi
  local raw
  raw="$(LC_ALL=C grep -aoE 'LUTT_MOD_EDITION=[A-Za-z0-9._-]+:[A-Za-z0-9._-]+' "$dll" | head -n 1 || true)"
  if [[ -z "$raw" ]]; then
    echo "third_party"
  else
    echo "${raw#LUTT_MOD_EDITION=}"
  fi
}

update_user_reg() {
  local user_reg="$1"
  local ts="$2"
  local bak="${user_reg}.lutt_backup_${ts}"
  cp -p "$user_reg" "$bak"
  echo "Backed up user.reg -> $bak"

  python3 - "$user_reg" <<'PY'
import pathlib, re, sys

path = pathlib.Path(sys.argv[1])
text = path.read_text(encoding="utf-8", errors="replace")
section_hdr = "[Software\\\\Wine\\\\DllOverrides]"
entry = '"winhttp"="native,builtin"'

lines = text.splitlines()
out = []
in_section = False
found_section = False
wrote_entry = False

for line in lines:
    stripped = line.strip()
    if stripped.startswith("[") and stripped.endswith("]"):
        if in_section and not wrote_entry:
            out.append(entry)
            wrote_entry = True
        in_section = (stripped.lower() == section_hdr.lower())
        if in_section:
            found_section = True
        out.append(line)
        continue
    if in_section and re.match(r'^"winhttp"\s*=', stripped, re.IGNORECASE):
        if not wrote_entry:
            out.append(entry)
            wrote_entry = True
        continue
    out.append(line)

if in_section and not wrote_entry:
    out.append(entry)
elif not found_section:
    if out and out[-1] != "":
        out.append("")
    out.append(section_hdr)
    out.append(entry)

path.write_text("\n".join(out) + "\n", encoding="utf-8")
PY
  echo "Set \"winhttp\"=\"native,builtin\" under [Software\\\\Wine\\\\DllOverrides]"
}

write_d3dmetal_preset() {
  local prefix="$1"
  local cfg_dir=""
  if [[ -d "$prefix/drive_c/users" ]]; then
    local u
    for u in "$prefix/drive_c/users/"*; do
      [[ -d "$u" ]] || continue
      local base
      base="$(basename "$u")"
      if [[ "$base" != "Public" ]]; then
        cfg_dir="$u/AppData/Local/LightUpTheTown/Saved/CoopMod"
        break
      fi
    done
  fi
  if [[ -z "$cfg_dir" ]]; then
    echo "Warning: could not locate AppData/Local inside bottle to write qol.toml."
    return 0
  fi
  mkdir -p "$cfg_dir"
  local qol="$cfg_dir/qol.toml"
  if [[ -f "$qol" ]]; then
    cp -p "$qol" "${qol}.bak"
    if grep -qE '^\s*preset\s*=' "$qol"; then
      python3 - "$qol" <<'PY'
import pathlib, re, sys
p = pathlib.Path(sys.argv[1])
t = p.read_text(encoding="utf-8")
t = re.sub(r'(?m)^\s*preset\s*=\s*"[^"]*"', 'preset = "D3DMetalMac"', t, count=1)
p.write_text(t, encoding="utf-8")
PY
    else
      printf '\n[graphics]\npreset = "D3DMetalMac"\n' >> "$qol"
    fi
  else
    cat > "$qol" <<'TOML'
[graphics]
preset = "D3DMetalMac"
TOML
  fi
  echo "Wrote preset = \"D3DMetalMac\" to $qol"
}

if [[ -n "$GAME_DIR" ]]; then
  GAME_DIR="$(resolve_game_dir "$GAME_DIR")" || {
    echo "Error: '$GAME_DIR' does not contain $GAME_EXE_REL" >&2
    exit 1
  }
else
  GAME_DIR="$(scan_bottles)" || {
    echo "Could not auto-detect Light Up The Town in CrossOver, Whisky, Kegworks, or Wine bottles." >&2
    echo "Re-run with: $0 --game-dir \"/path/to/Light Up The Town\"" >&2
    exit 1
  }
fi

echo "Found game folder: $GAME_DIR"
TARGET_DLL="$GAME_DIR/$PROXY_DLL_REL"
BIN_DIR="$(dirname "$TARGET_DLL")"

if [[ "$UNINSTALL" -eq 1 ]]; then
  rm -f "$TARGET_DLL"
  if [[ -f "$BIN_DIR/$PREV_EDITION_BAK" ]]; then
    mv -f "$BIN_DIR/$PREV_EDITION_BAK" "$TARGET_DLL"
    echo "Removed LUTT-Coop and restored $PREV_EDITION_BAK."
  elif [[ -f "$BIN_DIR/$THIRDPARTY_BAK" ]]; then
    mv -f "$BIN_DIR/$THIRDPARTY_BAK" "$TARGET_DLL"
    echo "Removed LUTT-Coop and restored $THIRDPARTY_BAK."
  else
    echo "Removed $TARGET_DLL. Solo and co-op saves were left intact."
  fi
  exit 0
fi

if [[ -z "$DLL_SRC" ]]; then
  for cand in \
    "$SCRIPT_DIR/winhttp.dll" \
    "$SCRIPT_DIR/../../winhttp.dll" \
    "$SCRIPT_DIR/../../LightUpTheTown/Binaries/Win64/winhttp.dll" \
    "$SCRIPT_DIR/../../target/release/winhttp.dll"; do
    if [[ -f "$cand" ]]; then
      DLL_SRC="$cand"
      break
    fi
  done
fi

if [[ -z "$DLL_SRC" || ! -f "$DLL_SRC" ]]; then
  echo "Error: winhttp.dll not found. Pass --dll /path/to/winhttp.dll." >&2
  exit 1
fi

SRC_KIND="$(detect_marker "$DLL_SRC")"
if [[ "$SRC_KIND" != "${EXPECTED_EDITION}:"* ]]; then
  echo "Warning: selected DLL marker is '${SRC_KIND}', expected '${EXPECTED_EDITION}:${MOD_VERSION}'."
fi

EXE_SHA="$(shasum -a 256 "$GAME_DIR/$GAME_EXE_REL" | awk '{print tolower($1)}')"
if [[ "$EXE_SHA" != "$EXPECTED_EXE_SHA256" ]]; then
  echo "Warning: game EXE SHA-256 ($EXE_SHA) differs from expected stock hash."
  if [[ "$FORCE" -ne 1 ]]; then
    read -r -p "Continue anyway? [y/N]: " ans
    [[ "$ans" =~ ^[Yy]$ ]] || { echo "Cancelled."; exit 1; }
  fi
else
  echo "Game EXE SHA-256 verified."
fi

EXISTING_KIND="$(detect_marker "$TARGET_DLL")"
case "$EXISTING_KIND" in
  none)
    ;;
  coop:*)
    echo "Upgrading existing LUTT-Coop (${EXISTING_KIND}) to ${EXPECTED_EDITION}:${MOD_VERSION}."
    ;;
  third_party)
    cp -p "$TARGET_DLL" "$BIN_DIR/$THIRDPARTY_BAK"
    echo "Backed up unknown winhttp.dll -> $THIRDPARTY_BAK"
    ;;
  *)
    echo "Found different LUTT edition (${EXISTING_KIND})."
    if [[ "$FORCE" -ne 1 ]]; then
      read -r -p "Back it up to $PREV_EDITION_BAK and install LUTT-Coop v${MOD_VERSION}? [y/N]: " ans
      [[ "$ans" =~ ^[Yy]$ ]] || { echo "Cancelled."; exit 1; }
    fi
    cp -p "$TARGET_DLL" "$BIN_DIR/$PREV_EDITION_BAK"
    echo "Backed up previous edition -> $PREV_EDITION_BAK"
    ;;
esac

cp -f "$DLL_SRC" "$TARGET_DLL"
echo "Installed LUTT-Coop winhttp.dll -> $TARGET_DLL"

if PREFIX="$(find_bottle_prefix "$GAME_DIR")"; then
  TS="$(date +%Y%m%d_%H%M%S)"
  if [[ -f "$PREFIX/user.reg" ]]; then
    update_user_reg "$PREFIX/user.reg" "$TS"
  fi
  if [[ "$WRITE_D3DMETAL" -eq 1 ]]; then
    write_d3dmetal_preset "$PREFIX"
  else
    read -r -p "Apply D3DMetalMac preset in Saved/CoopMod/qol.toml? [y/N]: " d3d_ans
    if [[ "$d3d_ans" =~ ^[Yy]$ ]]; then
      write_d3dmetal_preset "$PREFIX"
    fi
  fi
else
  echo "Note: Could not locate bottle user.reg. Add winhttp=native,builtin in winecfg manually."
fi

cat <<'NOTES'

Launch notes:
- DirectX 12 via D3DMetal (Apple Silicon GPTK / CrossOver): recommended starting point;
  enable D3DMetal in your bottle settings and leave launch options clear.
- DirectX 11 fallback (-dx11): if you hit shader stutters, black skies, or Lumen artifacts
  under D3DMetal, add -dx11 to the game's Steam Launch Options inside the bottle.
- Networking note: LAN Direct IP works without extra overlay setup inside Wine. Steam relay
  depends on the bottle's Windows Steam client running normally.
- Reminder: This helper has not been tested on physical Mac hardware. Back up your bottle
  or saves before making changes.
NOTES
