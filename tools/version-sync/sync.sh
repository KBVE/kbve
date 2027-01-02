#!/bin/sh
# An app's version, written everywhere it belongs.
#
#   sync.sh bump <app> <version>   release: the doc, version.toml and, for dev images, every manifest
#   sync.sh version <app>          print the version the doc declares
#   sync.sh stamp <app>            write that version into the files built from it
#   sync.sh apps <version.toml>    print the apps released by that file
#   sync.sh deploy <app>           point the manifests at the version the doc declares
#
# The doc's `version:` is the source of truth. A bump is one pull request to dev:
# merging it publishes the image, and the release from dev to main, which Argo
# follows, cannot merge before the image exists. So a manifest may name a tag
# that is not built yet on dev, but never on main. Images published from main
# keep their old manifest until the new tag exists, then deploy updates it.
#
# A bump leaves the version_target (Cargo.toml, deno.json) and its Cargo.lock
# entry alone: touching them wakes the tests of every Rust project. The image
# build stamps them instead.
#
# docs/project/*.mdx is the index: its frontmatter says where an app's version
# lives and which manifests run it.
#
# POSIX sh, and no `sed -i`, which GNU, BSD and busybox each spell differently.
set -eu

die() { echo "version-sync: $*" >&2; exit 1; }

edit() {
    expr=$1
    file=$2
    sed "$expr" "$file" > "$file.tmp" && mv "$file.tmp" "$file"
}

MODE=${1:-}
APP=${2:-}
NEW_VERSION=${3:-}
case "$MODE" in
bump)
    [ -n "$APP" ] && [ -n "$NEW_VERSION" ] || die "usage: sync.sh $MODE <app> <version>"
    ;;
version | stamp | apps | deploy)
    [ -n "$APP" ] || die "usage: sync.sh $MODE <app>"
    ;;
*)
    die 'usage: sync.sh {bump <app> <version>|version <app>|stamp <app>|apps <version.toml>|deploy <app>}'
    ;;
esac

# Run from the repo root regardless of where this was invoked, so every path a
# doc names resolves the same way it reads.
cd "$(dirname "$0")/../.."

if [ "$MODE" = apps ]; then
    awk -v want="$APP" '
        function flush() { if (toml == want && app != "") print app; toml = app = "" }
        FNR == 1 { flush(); n = 0; inp = 0 }
        /^---$/ { n++; if (n == 2) flush(); next }
        n != 1 { next }
        /^[^ ]/ { if (inp) flush(); inp = 0 }
        /^parts:/ { flush(); inp = 1; next }
        inp && /^    - / { flush() }
        { l = inp ? substr($0, 7) : $0; v = l; sub(/^[^:]*: */, "", v); gsub(/"/, "", v) }
        l ~ /^app_name: / { app = v }
        l ~ /^version_toml: / { toml = v }
        END { flush() }
    ' docs/project/*.mdx
    exit 0
fi

# An app is a doc's own app_name, or one entry of its `parts:` list: a page for a
# product of several releases (KBVE MC) carries the others there.
PART=
DOC=$(grep -l "^app_name: *$APP\$" docs/project/*.mdx 2>/dev/null | head -1)
if [ -z "$DOC" ]; then
    DOC=$(grep -lE "^      app_name: *$APP\$" docs/project/*.mdx 2>/dev/null | head -1)
    PART=1
fi
[ -n "$DOC" ] || die "no docs/project/*.mdx declares app_name: $APP"

# The app's frontmatter -- for a part, its entry unindented to top level -- and
# never the body, whose tables and code blocks would otherwise match as keys.
fm_of() {
    awk -v app="$APP" -v part="$PART" '
        function flush(  i) {
            if (hit) { for (i = 1; i <= k; i++) print b[i]; done = 1 }
            k = 0; hit = 0
        }
        /^---$/ { n++; if (n == 2) { flush(); exit } next }
        n != 1 || done { next }
        !part { print; next }
        /^parts:/ { inp = 1; next }
        inp && /^[^ ]/ { flush(); inp = 0 }
        !inp { next }
        /^    - / { flush() }
        { l = substr($0, 7); b[++k] = l; if (l == "app_name: " app) hit = 1 }
    ' "$1"
}

front() {
    fm_of "${2:-$DOC}" | awk -v key="$1" '
        $0 ~ "^" key ": " {
            sub("^" key ": *", "")
            gsub(/^"|"$/, "")
            print
            exit
        }
    '
}

# A part's version line is its entry's own, six spaces in.
set_doc_version() {
    if [ -z "$PART" ]; then
        edit "s|^version: *\".*\"|version: \"$1\"|" "$DOC"
        return
    fi
    awk -v app="$APP" -v v="$1" '
        function flush(  i) {
            for (i = 1; i <= k; i++) {
                if (hit && b[i] ~ /^      version: /) sub(/version: .*/, "version: \"" v "\"", b[i])
                print b[i]
            }
            k = 0; hit = 0
        }
        /^---$/ { n++ }
        n == 1 && /^parts:/ { inp = 1; print; next }
        inp && (/^[^ ]/ || /^---$/) { flush(); inp = 0 }
        !inp { print; next }
        /^    - / { flush() }
        { b[++k] = $0; if (substr($0, 7) == "app_name: " app) hit = 1 }
        END { flush() }
    ' "$DOC" > "$DOC.tmp" && mv "$DOC.tmp" "$DOC"
    [ "$(front version)" = "$1" ] || die "$DOC: no version line in the $APP part"
}

IMAGE=$(front image)
VERSION_TOML=$(front version_toml)
[ -n "$VERSION_TOML" ] || die "$DOC has no version_toml:"
[ -f "$VERSION_TOML" ] || die "$VERSION_TOML does not exist (named by $DOC)"

PREVIOUS=$(front version)

# The manifest the app is BUILT from, as opposed to the version.toml that says
# which build to publish. For a Rust service that is its Cargo.toml, and the
# version in it is what the binary answers /health with and prints on its first
# line of log.
#
# Optional: a doc that names none just keeps the two files bump already wrote.
VERSION_TARGET=$(front version_target)

# Rewrites the FIRST version line in a file, which is the package version --
# a Cargo.toml has a dozen more further down belonging to dependencies, and
# rewriting those would repin half the workspace at this app's version.
#
# Handles both spellings in the tree: TOML `version = "x"` and the JSON
# `"version": "x"` that services/functions/deno/deno.json carries.
#
# The leading-space class is a character class rather than a literal space run:
# the package.json files in this tree are tab-indented, and a space-only match
# walked straight past them -- silently, because a version_target that matches
# nothing prints the same line as one that matched.
bump_version_target() {
    awk -v v="$2" '
        !done && /^[[:space:]]*"?version"? *[:=] *"/ {
            # The JSON spelling carries a trailing comma and the TOML one does
            # not, so it is put back rather than matched around.
            tail = ($0 ~ /, *$/) ? "," : ""
            sub(/"[^"]*" *,? *$/, "\"" v "\"" tail)
            done = 1
        }
        { print }
    ' "$1" > "$1.tmp" && mv "$1.tmp" "$1"
}

# The committed Cargo.lock still records the member at its committed version,
# so the stamped tree would otherwise only build without --locked.
stamp_lock() {
    [ -f Cargo.lock ] || return 0
    pkg=$(awk '
        /^\[/ { p = ($0 == "[package]") }
        p && /^name *= *"/ { sub(/^name *= *"/, ""); sub(/".*/, ""); print; exit }
    ' "$1")
    [ -n "$pkg" ] || return 0
    # A workspace member has no `source` line, which keeps a registry crate of
    # the same name out of it.
    awk -v pkg="$pkg" -v v="$2" '
        function flush(  i) {
            if (hit && !src && vi) sub(/"[^"]*"$/, "\"" v "\"", buf[vi])
            for (i = 1; i <= n; i++) print buf[i]
            n = 0; hit = 0; src = 0; vi = 0
        }
        /^\[/ { flush() }
        { buf[++n] = $0 }
        $0 == "name = \"" pkg "\"" { hit = 1 }
        /^version = "/ && !vi { vi = n }
        /^source = / { src = 1 }
        END { flush() }
    ' Cargo.lock > Cargo.lock.tmp && mv Cargo.lock.tmp Cargo.lock
    echo "  and in Cargo.lock's entry for $pkg"
}

# Nothing but the number, on stdout, so a CI job can assign it: the tag it
# publishes and the version the doc declares are then the same string by
# construction rather than by two sed expressions agreeing.
if [ "$MODE" = version ]; then
    [ -n "$PREVIOUS" ] || die "$DOC has no version:"
    echo "$PREVIOUS"
    exit 0
fi

# Write the doc's version into the files that are built from it, in whatever
# working tree this runs in. Meant for CI, before the build reads them -- the
# result is deliberately not committed, which is what makes the doc the only
# place a release is written down.
#
# Safe to run when they already agree: it rewrites both to the doc's value and
# says what it did, so a tree that was already in step is a no-op that prints.
if [ "$MODE" = stamp ]; then
    [ -n "$PREVIOUS" ] || die "$DOC has no version:"
    # 17.12.0.001-2 is a build of 17.12.0, and names the image more exactly.
    case $(sed -n 's/^version *= *"\(.*\)".*/\1/p' "$VERSION_TOML" | head -1) in
    "$PREVIOUS".* | "$PREVIOUS"-*) ;;
    *) edit "s|^version *= *\".*\"|version = \"$PREVIOUS\"|" "$VERSION_TOML" ;;
    esac
    echo "version-sync: $APP stamped at $PREVIOUS in $VERSION_TOML"
    if [ -n "$VERSION_TARGET" ] && [ "$VERSION_TARGET" != "$VERSION_TOML" ]; then
        [ -f "$VERSION_TARGET" ] || die "$VERSION_TARGET does not exist (named by $DOC)"
        bump_version_target "$VERSION_TARGET" "$PREVIOUS"
        echo "  and in $VERSION_TARGET, which is what the build stamps into the binary"
        case "$VERSION_TARGET" in
        *Cargo.toml) stamp_lock "$VERSION_TARGET" "$PREVIOUS" ;;
        esac
    fi
    exit 0
fi

VERSION=$PREVIOUS
[ "$MODE" = bump ] && VERSION=$NEW_VERSION
[ -n "$VERSION" ] || die "$DOC has no version:"

write_bump() {
    [ "$MODE" = bump ] || return 0
    edit "s|^version *= *\".*\"|version = \"$VERSION\"|" "$VERSION_TOML"
    set_doc_version "$VERSION"
    echo "version-sync: $APP bumped from $PREVIOUS to $VERSION in $VERSION_TOML and $DOC"
}

# A doc names either one manifest or a list of them; both spellings exist in the
# tree already.
MANIFESTS=$(fm_of "$DOC" | awk '
    /^deployment_yaml: / { sub(/^deployment_yaml: */, ""); print; next }
    /^deployment_yamls:/ { list = 1; next }
    list && /^ *- / { sub(/^ *- */, ""); print; next }
    list && /^[^ ]/ { list = 0 }
')
if [ -z "$IMAGE" ]; then
    [ "$MODE" = bump ] && [ -z "$MANIFESTS" ] || die "$DOC has no image:"
    write_bump
    exit 0
fi
if [ -z "$MANIFESTS" ]; then
    [ "$MODE" = bump ] || die "$DOC names no deployment_yaml"
    write_bump
    echo "  $DOC names no deployment_yaml, so whatever runs $IMAGE still names the old version"
    exit 0
fi

# Matched on the image basename rather than on the full reference, so a manifest
# still pointing at the registry this workspace moved off gets rewritten too --
# the registry is part of what is being propagated, not a precondition for it.
BASE=${IMAGE##*/}
changed=0

# Matching on the basename alone is not enough: kube/cube/local/docker-compose.yml
# runs `bitnami/kubectl:latest`, a third-party image that merely ends in the same
# word. Treating that as ours would repoint someone else's image at our registry.
#
# So the owner path has to match too. OWNER is the path element after the
# registry host -- `kbve` in both ghcr.io/kbve/kubectl and
# ghcr.io/kbve/kbve/kubectl -- which is what distinguishes an
# image this workspace publishes from one it merely runs.
# A reference may or may not carry a registry host: `kbve/kubectl` and
# `ghcr.io/kbve/kbve/kubectl` both name the same owner. A dot
# in the first element is what distinguishes a hostname from an owner, which is
# the same rule the OCI spec uses to decide whether to prepend a default
# registry.
OWNER=$(printf '%s' "$IMAGE" | awk -F/ '{print ($1 ~ /\./) ? $2 : $1}')
[ -n "$OWNER" ] || die "cannot read an owner from image: $IMAGE"
# Anchored at the start of the line so a commented-out reference is not
# mistaken for a live one. kube/kubevirt/keda/scaled-jobs.yaml carries a
# disabled block whose image line is real YAML behind a `#`; counting it made
# the "no image line" guard pass on the strength of a line sed would never
# touch.
EMATCH="^ *image: [^ ]*/$OWNER/([^ ]*/)?$BASE:"

# The doc is the index, so an incomplete index is a silent half-migration: the
# manifests it lists get repointed, the ones it forgot keep pulling the old
# registry, and nothing says so. kubectl's doc listed fifteen files while twenty
# referenced the image.
#
# Cheap to check, because the tree can be asked directly. Anything carrying this
# image and not named by the doc is a failure, not a warning -- a warning here
# scrolls past in CI output.
unlisted=''
for found in $(grep -rlE "$EMATCH" kube 2>/dev/null); do
    echo "$MANIFESTS" | grep -qxF "$found" || unlisted="$unlisted $found"
done
if [ -n "$unlisted" ]; then
    echo "version-sync: $DOC does not list every manifest carrying $BASE:" >&2
    for f in $unlisted; do echo "    $f" >&2; done
    die 'add them to deployment_yamls, or those manifests stay on the old registry'
fi

# Everything is checked before anything is written.
for manifest in $MANIFESTS; do
    [ -f "$manifest" ] || die "$manifest does not exist (named by $DOC)"
    grep -qE "$EMATCH" "$manifest" || die "$manifest has no image line for $BASE"
done

write_bump
if [ "$MODE" = bump ] && grep -Eq '^publish_on *= *"main" *$' "$VERSION_TOML"; then
    echo "  $IMAGE publishes from main; run sync.sh deploy $APP after $IMAGE:$VERSION is published"
    exit 0
fi
for manifest in $MANIFESTS; do
    before=$(grep -cE "$EMATCH" "$manifest")
    edit "s|^\\( *image: \\)[^ ]*/$OWNER/\\([^ ]*/\\)\\{0,1\\}$BASE:.*\$|\\1$IMAGE:$VERSION|" "$manifest"
    echo "  $manifest -> $IMAGE:$VERSION ($before line(s))"
    changed=$((changed + before))
done

echo "version-sync: $APP at $VERSION, $changed image line(s)"
