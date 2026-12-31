#!/usr/bin/env bash
# Draw a MetaHuman's head as a still from its FBX export; see portrait.py.
#
#   apps/rentearth/bake/portrait.sh [name] [style...]
#
# name is the export under target/rentearth-fbx (export_fbx.sh writes it);
# styles default to comic, the house style; ghibli and painted are kept and
# drawn when named. Each style is drawn with and without the beard into
# target/rentearth-portrait/<name>; SHOT=body, SMILE=1 and
# EXPRESSION=<preset> (see portrait.py) are passed through and named in the
# file. Expressions are evaluated first with OpenRigLogic (openriglogic.sh)
# from RENTEARTH_DNA, the character's head DNA; until an export carries its
# own, the archetype face in the engine stands in.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
name="${1:-rentearth-technician}"
shift || true
styles=("${@:-comic}")
read -r -a styles <<< "${styles[*]}"
blender="${BLENDER:-$(command -v blender || echo /Applications/Blender.app/Contents/MacOS/Blender)}"
src="$root/target/rentearth-fbx/$name"
out="$root/target/rentearth-portrait/$name"
[[ -f "$src/face.fbx" ]] || { echo "portrait: no export at $src; run export_fbx.sh $name" >&2; exit 2; }
[[ -x "$blender" ]] || { echo "portrait: need Blender" >&2; exit 2; }
mkdir -p "$out"

if [[ -n "${EXPRESSION:-}" ]]; then
    uv run --project "$here/../../../packages/kbve-py" --extra story python -c 'import sys; from kbve.story import drawing, project; project.use(sys.argv[1] + "/story.toml"); drawing.express(sys.argv[2])' "$here" "$name"
fi

for style in "${styles[@]}"; do
    for beard in 1 0; do
        tag="$style"
        [[ "${SHOT:-portrait}" == portrait ]] || tag="$tag-$SHOT"
        [[ "${SMILE:-0}" == 0 ]] || tag="$tag-smile"
        [[ -z "${EXPRESSION:-}" ]] || tag="$tag-$EXPRESSION"
        [[ $beard == 1 ]] || tag="$tag-clean"
        png="$out/$tag.png"
        STYLE="$style" BEARD="$beard" "$blender" -b --factory-startup --python-exit-code 1 \
            -P "$here/../../../packages/kbve-py/kbve/story/portrait.py" -- "$src" "$png" \
            --looks "$here/looks.json" --gear "$here/../game/assets/models/$name/gear" \
            --maps "$here/../source/metahuman/${name#rentearth-}/Maps" > "$out/$tag.log" 2>&1 \
            || { tail -20 "$out/$tag.log" >&2; exit 1; }
        grep "^portrait:" "$out/$tag.log"
    done
done
