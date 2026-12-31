#!/usr/bin/env bash
# Export a MetaHuman as FBX from Unreal, then turn it into the game's glTF in
# Blender: one .glb per sequence under game/assets/models/<name>.
#
#   apps/rentearth/bake/export_fbx.sh [name]
#
# RENTEARTH_BAKE_PREVIEW=1 writes to game/assets/preview/ instead, which git
# ignores and the game loads with RENTEARTH_PREVIEW=1: a sequence is looked at
# in the museum before it reaches the committed file. RENTEARTH_FBX_REUSE=1
# keeps Unreal's last export of the character and runs Blender alone.
# Same project and engine resolution as bake.sh; Blender from PATH or BLENDER.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
name="${1:-technician}"
project="${RENTEARTH_UE_PROJECT:-$HOME/azure/DirectorCuts/DirectorCuts.uproject}"
[[ -d "$project" ]] && project="$(ls "$project"/*.uproject | head -1)"
ue="${UE_ROOT:-$HOME/Games/UE_5.9}"
editor="$ue/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor"
[[ -x "$editor" ]] || editor="$ue/Engine/Binaries/Linux/UnrealEditor"
blender="${BLENDER:-$(command -v blender || echo /Applications/Blender.app/Contents/MacOS/Blender)}"
[[ -f "$project" && -x "$editor" && -x "$blender" ]] || { echo "export_fbx: need Unreal, a project and Blender" >&2; exit 2; }

fbx="$root/target/rentearth-fbx/$name"
out="$root/apps/rentearth/game/assets/models/$name"
[[ "${RENTEARTH_BAKE_PREVIEW:-0}" == 1 ]] && out="$root/apps/rentearth/game/assets/preview/models/$name"
reuse=0
[[ "${RENTEARTH_FBX_REUSE:-0}" == 1 && -f "$fbx/face.fbx" ]] && reuse=1
[[ $reuse == 1 ]] || rm -rf "$fbx"
mkdir -p "$fbx" "$out"

if [[ $reuse == 0 ]]; then
set +e
RENTEARTH_FBX_OUT="$fbx" perl -e 'alarm shift; exec @ARGV' "${RENTEARTH_EXPORT_TIMEOUT:-1800}" \
    "$editor" "$project" /Engine/Maps/Entry -ExecCmds="py $here/export_fbx.py" \
    -unattended -nosplash -nosound -norhithread -windowed -ResX=800 -ResY=600 -abslog="$fbx/editor.log" > /dev/null 2>&1
set -e
grep -E "RENTEARTH_FBX|RENTEARTH_UAL|Error: .*Python|Traceback" "$fbx/editor.log" | cut -c1-300 || true
grep -q "RENTEARTH_FBX exit 0" "$fbx/editor.log" || { echo "export_fbx: editor did not finish; see $fbx/editor.log" >&2; exit 1; }
fi

# One file: every sequence and every texture once. The idle, the gaits and
# the jump are the mannequin's own from the source store; Manny's, which this
# export still retargets in Unreal and which they replace, are kept in the
# file as manny_<name> and the game plays them with RENTEARTH_GAITS=manny. The sequences that hold a
# rifle are a mannequin's, from the source store, put onto this skeleton by
# the bake itself.
rifle="$root/apps/rentearth/source/animations/gasp_rifle"
bare="$root/apps/rentearth/source/animations/gasp"
lyra="$root/apps/rentearth/source/animations/lyra"
wraith="$root/apps/rentearth/source/animations/paragon_wraith"
RENTEARTH_DCC="${RENTEARTH_DCC:-$root/apps/rentearth/source/metahuman/${name#rentearth-}/Maps}" \
"$blender" -b --python-exit-code 1 -P "$here/fbx_to_glb.py" -- "$fbx/face.fbx" "$fbx/textures" "$fbx/hair" "$out/character.glb" \
    "manny_walk@$fbx/walk.fbx" "manny_idle@$fbx/idle.fbx" "manny_jog@$fbx/jog.fbx" \
    "manny_jump@$fbx/jump.fbx" "manny_fall@$fbx/fall.fbx" "manny_land@$fbx/land.fbx" \
    "idle=$bare/M_Neutral_Stand_Idle_Loop.FBX" "walk=$bare/M_Neutral_Walk_Loop_F.FBX" \
    "jog=$bare/M_Neutral_Run_Loop_F.FBX" "jump=$bare/M_Neutral_Jump_F_Start_Stand_Lfoot.FBX" \
    "fall=$bare/M_Neutral_Jump_Loop_Fall.FBX" "land=$bare/M_Neutral_Jump_F_Land_Stand_Light_Lfoot.FBX" \
    "$fbx/step_up.fbx" "$fbx/climb_1m.fbx" "$fbx/climb_2m.fbx" \
    "$fbx/ledge.fbx" "$fbx/swim.fbx" "$fbx/tread.fbx" \
    "rifle_idle=$rifle/M_Neutral_Stand_Idle_Loop_Rifle.FBX" \
    "rifle_walk=$rifle/M_Neutral_Walk_Loop_F_Rifle.FBX" \
    "rifle_jog=$rifle/M_Neutral_Run_Loop_F_Rifle.FBX" \
    "rifle_jump=$rifle/M_Neutral_Jump_F_Start_Stand_Lfoot_Rifle.FBX" \
    "rifle_fall=$rifle/M_Neutral_Jump_Loop_Fall_Rifle.FBX" \
    "rifle_land=$rifle/M_Neutral_Jump_F_Land_Stand_Light_Lfoot_Rifle.FBX" \
    "rifle_sprint=$rifle/M_Neutral_Sprint_Loop_F_Rifle.FBX" \
    `# Aside, the set has two of each: RL and LR turn the hips toward the way` \
    `# gone, forty degrees; RR and LL turn them from it, and it walked one way` \
    `# with its feet pointed another.` \
    "rifle_walk_fr=$rifle/M_Neutral_Walk_Loop_FR_Rifle.FBX" \
    "rifle_walk_r=$rifle/M_Neutral_Walk_Loop_RL_Rifle.FBX" \
    "rifle_walk_br=$rifle/M_Neutral_Walk_Loop_BR_Rifle.FBX" \
    "rifle_walk_b=$rifle/M_Neutral_Walk_Loop_B_Rifle.FBX" \
    "rifle_walk_bl=$rifle/M_Neutral_Walk_Loop_BL_Rifle.FBX" \
    "rifle_walk_l=$rifle/M_Neutral_Walk_Loop_LR_Rifle.FBX" \
    "rifle_walk_fl=$rifle/M_Neutral_Walk_Loop_FL_Rifle.FBX" \
    "rifle_jog_fr=$rifle/M_Neutral_Run_Loop_FR_Rifle.FBX" \
    "rifle_jog_r=$rifle/M_Neutral_Run_Loop_RL_Rifle.FBX" \
    "rifle_jog_br=$rifle/M_Neutral_Run_Loop_BR_Rifle.FBX" \
    "rifle_jog_b=$rifle/M_Neutral_Run_Loop_B_Rifle.FBX" \
    "rifle_jog_bl=$rifle/M_Neutral_Run_Loop_BL_Rifle.FBX" \
    "rifle_jog_l=$rifle/M_Neutral_Run_Loop_LR_Rifle.FBX" \
    "rifle_jog_fl=$rifle/M_Neutral_Run_Loop_FL_Rifle.FBX" \
    "rifle_crouch_walk_fr=$rifle/M_Neutral_Crouch_Loop_FR_Rifle.FBX" \
    "rifle_crouch_walk_r=$rifle/M_Neutral_Crouch_Loop_RL_Rifle.FBX" \
    "rifle_crouch_walk_br=$rifle/M_Neutral_Crouch_Loop_BR_Rifle.FBX" \
    "rifle_crouch_walk_b=$rifle/M_Neutral_Crouch_Loop_B_Rifle.FBX" \
    "rifle_crouch_walk_bl=$rifle/M_Neutral_Crouch_Loop_BL_Rifle.FBX" \
    "rifle_crouch_walk_l=$rifle/M_Neutral_Crouch_Loop_LR_Rifle.FBX" \
    "rifle_crouch_walk_fl=$rifle/M_Neutral_Crouch_Loop_FL_Rifle.FBX" \
    "rifle_crouch_idle=$rifle/M_Neutral_Crouch_Idle_Loop_Rifle.FBX" \
    "rifle_crouch_walk=$rifle/M_Neutral_Crouch_Loop_F_Rifle.FBX" \
    "sprint=$bare/M_Neutral_Sprint_Loop_F.FBX" \
    "mantle=$bare/M_Neutral_Traversal_Mantle_1_0_stand_F_Lfoot.FBX" \
    "rifle_aim=$lyra/MM_Rifle_Idle_ADS.FBX" \
    `# Lyra's hits, by the side the blow came from, lightest first.` \
    "rifle_hit_f_1=$lyra/MM_HitReact_Front_Lgt_01.FBX" \
    "rifle_hit_f_2=$lyra/MM_HitReact_Front_Lgt_02.FBX" \
    "rifle_hit_f_3=$lyra/MM_HitReact_Front_Med_01.FBX" \
    "rifle_hit_f_4=$lyra/MM_HitReact_Front_Med_02.FBX" \
    "rifle_hit_f_5=$lyra/MM_HitReact_Front_Hvy_01.FBX" \
    "rifle_hit_b_1=$lyra/MM_HitReact_Back_Lgt_01.FBX" \
    "rifle_hit_b_2=$lyra/MM_HitReact_Back_Med_01.FBX" \
    "rifle_hit_l_1=$lyra/MM_HitReact_Left_Lgt_01.FBX" \
    "rifle_hit_l_2=$lyra/MM_HitReact_Left_Med_01.FBX" \
    "rifle_hit_r_1=$lyra/MM_HitReact_Right_Lgt_01.FBX" \
    "rifle_hit_r_2=$lyra/MM_HitReact_Right_Med_01.FBX" \
    "rifle_death=$wraith/Death_Forward.FBX" \
    "rifle_death_back=$wraith/Death_Backward.FBX" \
    "getup_from_b=$bare/M_ragdoll_getup_stand_B.FBX" \
    "getup_from_f=$bare/M_ragdoll_getup_stand_F.FBX" \
    "rifle_melee=$lyra/MM_Rifle_Melee.FBX" \
    "rifle_toss=$lyra/MM_Rifle_GrenadeToss.FBX" \
    "rifle_reload=$lyra/MM_Rifle_Reload.FBX" \
    "rifle_dryfire=$lyra/MM_Rifle_DryFire.FBX" \
    "dash_b=$lyra/MM_Dash_Backward.FBX" \
    "dash_l=$lyra/MM_Dash_Left.FBX" \
    "dash_r=$lyra/MM_Dash_Right.FBX" \
    "turn_l=$bare/M_Neutral_Idle_turn_left.FBX" \
    "turn_r=$bare/M_Neutral_Idle_turn_right.FBX" \
    "land_heavy=$bare/M_Neutral_Jump_F_Land_Stand_Heavy_Lfoot.FBX" \
    "land_roll=$bare/M_Neutral_Jump_F_Land_Roll_Lfoot.FBX" \
    "land_stumble=$bare/M_Neutral_Jump_F_Land_Stumble_Lfoot.FBX" \
    "slide=$bare/M_Neutral_Slide_FootOut_Loop.FBX" \
    "crouch_down=$bare/M_Neutral_Transition_Stand_to_Crouch.FBX" \
    "crouch_up=$bare/M_Neutral_Transition_Crouch_to_Stand.FBX" \
    "sit=$bare/M_interaction_bench_idle_loop.FBX" \
    "sit_up=$bare/M_interaction_bench_out_to_stand.FBX" \
    "crouch_idle_break_1=$bare/M_Neutral_Crouch_Idle_Break_v01.FBX" \
    "crouch_idle_break_2=$bare/M_Neutral_Crouch_Idle_Break_v02.FBX" \
    "crouch_idle_break_3=$bare/M_Neutral_Crouch_Idle_Break_v03.FBX" \
    "crouch_idle_break_4=$bare/M_Neutral_Crouch_Idle_Break_v04.FBX" \
    "crouch_idle_break_5=$bare/M_Neutral_Crouch_Idle_Break_v05.FBX" \
    "rifle_turn_l=$rifle/M_Neutral_Idle_turn_left_Rifle.FBX" \
    "rifle_turn_r=$rifle/M_Neutral_Idle_turn_right_Rifle.FBX" \
    "rifle_land_heavy=$rifle/M_Neutral_Jump_F_Land_Stand_Heavy_Lfoot_Rifle.FBX" \
    "rifle_land_roll=$rifle/M_Neutral_Jump_F_Land_Roll_Lfoot_Rifle.FBX" \
    "rifle_land_stumble=$rifle/M_Neutral_Jump_F_Land_Stumble_Lfoot_Rifle.FBX" \
    "rifle_crouch_down=$rifle/M_Neutral_Transition_Stand_to_Crouch_Rifle.FBX" \
    "rifle_crouch_up=$rifle/M_Neutral_Transition_Crouch_to_Stand_Rifle.FBX" \
    "relaxed_idle=$bare/M_Relaxed_Stand_Idle_Loop.FBX" \
    "relaxed_walk=$bare/M_Relaxed_Walk_Loop_F.FBX" \
    "relaxed_jog=$bare/M_Relaxed_Run_Loop_F.FBX" \
    "idle_break_1=$bare/M_Neutral_Stand_Idle_Break_v01.FBX" \
    "idle_break_2=$bare/M_Neutral_Stand_Idle_Break_v02.FBX" \
    "idle_break_3=$bare/M_Neutral_Stand_Idle_Break_v03.FBX" \
    "idle_break_4=$bare/M_Neutral_Stand_Idle_Break_v04.FBX" \
    "relaxed_idle_break_1=$bare/M_Relaxed_Stand_Idle_Break_v01.FBX" \
    "relaxed_idle_break_2=$bare/M_Relaxed_Stand_Idle_Break_v02.FBX" \
    "relaxed_idle_break_3=$bare/M_Relaxed_Stand_Idle_Break_v03.FBX" \
    "relaxed_idle_break_4=$bare/M_Relaxed_Stand_Idle_Break_v04.FBX" \
    "relaxed_idle_break_5=$bare/M_Relaxed_Stand_Idle_Break_v05.FBX" \
    "relaxed_idle_break_6=$bare/M_Relaxed_Stand_Idle_Break_v06.FBX" \
    "relaxed_idle_break_7=$bare/LookAtPOI_test_relaxed_gesture_agree_v2.FBX" \
    "relaxed_idle_break_8=$bare/LookAtPOI_test_relaxed_gesture_come_on_in.FBX" \
    "relaxed_idle_break_9=$bare/LookAtPOI_test_relaxed_gesture_disagree_v2.FBX" \
    "rifle_idle_break_1=$rifle/M_Neutral_Stand_Idle_Break_v01_Rifle.FBX" \
    "rifle_idle_break_2=$rifle/M_Neutral_Stand_Idle_Break_v02_Rifle.FBX" \
    "rifle_idle_break_3=$rifle/M_Neutral_Stand_Idle_Break_v03_Rifle.FBX" \
    "crouch_idle=$bare/M_Neutral_Crouch_Idle_Loop.FBX" \
    "crouch_walk=$bare/M_Neutral_Crouch_Loop_F.FBX" \
    "idle_break_5=$bare/M_Neutral_Stand_Idle_Break_v05.FBX" \
    "idle_break_6=$bare/M_Neutral_Stand_Idle_Break_v06.FBX" \
    > "$fbx/blender.log" 2>&1 || { tail -20 "$fbx/blender.log" >&2; exit 1; }
grep "fbx_to_glb" "$fbx/blender.log" || true
rm -f "$out/walk.glb" "$out/idle.glb"
python3 -I "$here/four_weights.py" "$out"/*.glb
python3 -I "$here/still_tracks.py" "$out"/*.glb
python3 -I "$here/hair_lods.py" "$out"/*.glb
ls -la "$out"
