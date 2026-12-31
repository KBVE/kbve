#!/bin/sh
# export.sh against a cargo and an aseprite that only report what they were given: what
# registry-gen lists for a recoloured picture reaches recolour.lua as three separate
# values. Needs neither Aseprite nor a build.
#
#   sh tools/item-art/test.sh
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
WORK=$(mktemp -d "${TMPDIR:-/tmp}/item-art-test.XXXXXX")
trap 'rm -rf "$WORK"' EXIT

TAB=$(printf '\t')
mkdir -p "$WORK/bin" "$WORK/tools/item-art" "$WORK/docs/itemdb/art"
cp "$HERE/export.sh" "$WORK/tools/item-art/export.sh"
PATH="$WORK/bin:$PATH"
export ASEPRITE_LOG="$WORK/aseprite.log"

# registry-gen --recoloured: a line for each picture made out of another, its path, the
# other's, and a from=to for each colour, by tabs. Both names have a t in them, which is
# what an IFS of a backslash and t would cut a line at.
cat >"$WORK/bin/cargo" <<'EOF'
#!/bin/sh
printf '/assets/items/tool-green.png\t/assets/items/tool.png\t#e42019=#8ecc3a\t#111111=#222222\n'
printf '/assets/items/rod-blue.png\t/assets/items/rod.png\t#e42019=#0000ff\n'
EOF
cat >"$WORK/bin/aseprite" <<'EOF'
#!/bin/sh
printf '%s\n' "$@" >>"$ASEPRITE_LOG"
EOF
chmod +x "$WORK/bin/cargo" "$WORK/bin/aseprite"

PASSED=0
FAILED=0
ok() { PASSED=$((PASSED + 1)); }
bad() { FAILED=$((FAILED + 1)); printf 'not ok: %s\n' "$1" >&2; }

# gets <what> <line>: aseprite was handed this argument, whole.
gets() {
	if grep -Fx -- "$2" "$ASEPRITE_LOG" >/dev/null 2>&1; then
		ok
	else
		bad "$1: aseprite was not given \"$2\" in:"
		sed 's/^/    | /' "$ASEPRITE_LOG" >&2 || true
	fi
}

if sh "$WORK/tools/item-art/export.sh" >"$WORK/out" 2>&1; then
	ok
else
	bad "export.sh failed:"
	sed 's/^/    | /' "$WORK/out" >&2
fi

gets "the first picture is the one saved" "to=apps/kbve/web/public/assets/items/tool-green.png"
gets "the picture it is made of is the one opened" "from=docs/itemdb/art/tool.aseprite"
gets "both colours reach the script, by a tab" "colours=#e42019=#8ecc3a${TAB}#111111=#222222"
gets "the second picture is the one saved" "to=apps/kbve/web/public/assets/items/rod-blue.png"
gets "its source is the one opened" "from=docs/itemdb/art/rod.aseprite"
gets "its one colour is whole" "colours=#e42019=#0000ff"
if [ "$(grep -c '^--script$' "$ASEPRITE_LOG")" -eq 2 ]; then ok; else bad "aseprite did not run once for each picture"; fi

# With no sources in the tree there is nothing to export, and nothing runs.
rm -rf "$WORK/docs" "$ASEPRITE_LOG"
if sh "$WORK/tools/item-art/export.sh" >"$WORK/out" 2>&1; then ok; else bad "export.sh failed without the sources"; fi
if grep -F -- 'nothing to export' "$WORK/out" >/dev/null; then ok; else bad "export.sh does not say there is nothing to export"; fi
if [ -e "$ASEPRITE_LOG" ]; then bad "aseprite ran without the sources"; else ok; fi

printf 'item-art: %d passed, %d failed\n' "$PASSED" "$FAILED"
[ "$FAILED" -eq 0 ]
