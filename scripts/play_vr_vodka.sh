#!/usr/bin/env bash
# Starts GTA VI with VODKA's Linux build (linux/run.sh, Proton through umu-launcher) and the VR
# mod, with WiVRn as the OpenXR runtime. The Linux counterpart of play_vr_vodka.cmd; setup and
# known problems: docs/LINUX.md.
#
#   VODKA_DIR=<your VODKA folder, the one with vodka.exe and linux/run.sh>
#   GTA6_DIR=<your game folder, the one with game_scarlett_master.exe>
#   VIVR_MODS_DIR=<optional: the mod's files somewhere else than $VODKA_DIR/mods>
#
#   VODKA_DIR=... GTA6_DIR=... bash play_vr_vodka.sh
#   VODKA_DIR=... GTA6_DIR=... bash play_vr_vodka.sh --print-env   (shows what run.sh would use)
#
# Before: start WiVRn and connect the headset. For VR: no frame generation, HDR off in F10, no F7
# first-person view.
set -euo pipefail

fail() { printf '%s\n' "$*" >&2; exit 1; }
[[ -n ${VODKA_DIR:-} ]] || fail "Set VODKA_DIR first."
[[ -n ${GTA6_DIR:-} ]] || fail "Set GTA6_DIR first."
[[ -f $VODKA_DIR/linux/run.sh ]] || fail "linux/run.sh not found in \"$VODKA_DIR\" (VODKA's Linux build)."
[[ -f $GTA6_DIR/game_scarlett_master.exe ]] || fail "game_scarlett_master.exe not found in \"$GTA6_DIR\"."

mods=${VIVR_MODS_DIR:-$VODKA_DIR/mods}
[[ -f $mods/vivr_host.dll ]] || echo "Warning: no vivr_host.dll in \"$mods\": nothing will show in the headset." >&2
# VODKA always loads the mods folder beside vodka.exe; another folder is added with LARP_MODS_DIR.
if [[ -n ${VIVR_MODS_DIR:-} ]]; then export LARP_MODS_DIR="$VIVR_MODS_DIR"; fi

# The OpenXR runtime (WiVRn makes itself the active one when it starts).
runtime=${XR_RUNTIME_JSON:-}
for f in "${XDG_CONFIG_HOME:-$HOME/.config}/openxr/1/active_runtime.json" /etc/xdg/openxr/1/active_runtime.json; do
  if [[ -z $runtime && -e $f ]]; then runtime=$f; fi
done
[[ -n $runtime ]] || fail "No active OpenXR runtime: start WiVRn first."
echo "OpenXR runtime: $(readlink -f -- "$runtime")"
pgrep -f wivrn-server >/dev/null || echo "Warning: the WiVRn server isn't running: the headset will show nothing." >&2

# Proton turns on its OpenXR bridge (wineopenxr) only after it finds an OpenVR runtime, such as
# xrizer: WiVRn lists the one it found in openvrpaths.vrpath. The game runs in the Steam Runtime
# container, where the host's /usr is /run/host/usr (the same rule as WiVRn's Steam launch options).
vrpath="${XDG_CONFIG_HOME:-$HOME/.config}/openvr/openvrpaths.vrpath"
openvr=$(tr -d '\n\r\t' 2>/dev/null < "$vrpath" | sed -n 's/.*"runtime" *: *\[ *"\([^"]*\)".*/\1/p' || true)
if [[ -z $openvr ]]; then
  echo "Warning: no OpenVR runtime in $vrpath: Proton won't set up OpenXR. Install xrizer and restart WiVRn." >&2
elif [[ $openvr == /usr/* && -z ${VR_OVERRIDE:-} ]]; then
  export VR_OVERRIDE="/run/host$openvr"
fi
# WiVRn's runtime, its library and its socket, into that container.
export PRESSURE_VESSEL_IMPORT_OPENXR_1_RUNTIMES=1

# The mod's HUD panel makes the game quit about 1 s after start under Proton (vkd3d-proton),
# see docs/LINUX.md; VIVR_UI_CAPTURE=1 tries it again.
export VIVR_UI_CAPTURE=${VIVR_UI_CAPTURE:-0}

# VODKA settings from play_vr_vodka.cmd, except:
# - LARP_MFG_UNLOCKER=0: run.sh takes that one as a path.
# - LARP_DEPTH_OF_FIELD=0, LARP_DARK_EDGES=0, LARP_HEAT_HAZE=0 and LARP_UPSCALER_SCALE=0.58: with
#   them the game crashed about 2 s after VR came on under Linux, twice out of two; without them
#   VR ran for 17 minutes (docs/LINUX.md). The upscaler then follows your own F10 settings.
if [[ -d $VODKA_DIR/dlss ]]; then export LARP_DLSS_PATH="$VODKA_DIR/dlss"; fi
export LARP_FRAME_RATE=60 LARP_DS_TRIGGERS=1 LARP_PROMPTS=xbox LARP_TRAINER=1
# No generated frames in VR, and no aim vignette.
export LARP_FRAME_GENERATION=off LARP_AIM_VIGNETTE=0

opts=()
if [[ ${1:-} == --print-env ]]; then opts+=(--print-env); shift; fi
echo "The first launch translates all the shaders: it takes a while."
# run.sh adds --execute itself; what follows the second -- goes to the game.
exec bash "$VODKA_DIR/linux/run.sh" "${opts[@]}" "$GTA6_DIR/game_scarlett_master.exe" -- -- -skipToIIS "$@"
