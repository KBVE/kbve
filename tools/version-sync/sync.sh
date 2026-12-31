#!/bin/sh
# Move an app between the two halves of a release.
#
#   sync.sh bump <app> <version>   raise the version, WITHOUT touching manifests
#   sync.sh release <app> <version> bump, commit those files, push
#   sync.sh version <app>          print the version the doc declares
#   sync.sh upstream <app>         print the version the doc declares on the default branch's tip
#   sync.sh stamp <app>            write that version into the files built from it
#   sync.sh deploy <app>           point the manifests at the version the doc declares
#
# The doc's `version:` is the source of truth. `bump` is the one edit made by
# hand; `version` and `stamp` are how a build reads and applies it, and
# `deploy` is how the manifests catch up afterwards.
#
# `stamp` exists so that version.toml and the built Cargo.toml do not have to
# be committed in step with the doc. A release used to mean editing three files
# and hoping; missing one was silent and cost a cycle -- the build published an
# image while `deploy` read a stale doc, found the manifests already at that
# version, and exited 0 having shipped nothing. Now CI stamps the derived files
# into its own working tree before the build reads them.
#
# Policy: a bump commits the doc and version.toml only. The version_target
# (Cargo.toml, deno.json) and its Cargo.lock entry keep whatever version they
# hold in git and are stamped in CI; touching them, or running `cargo update -w`
# for a release, wakes the test job of every Rust project in the workspace.
#
# bump/deploy are two verbs rather than one, because the whole point is that
# they happen at different times. `bump` is the deliberate act that says a new image should
# exist; it is what the CI rules watch for, and when it runs that image has not
# been built yet. `deploy` is what runs after the build has pushed, when the tag
# is real.
#
# Collapsing them would write a manifest pointing at a tag that does not exist
# yet. That is not a hypothetical: a StatefulSet repointed at an unbuilt tag
# replaces its running pod, fails the pull, and stays down for the length of the
# build -- and a StatefulSet whose pod never goes Ready will not roll again on
# its own afterwards, so it stays down until someone deletes the pod by hand.
#
# The doc is the index, not a copy of it. docs/project/*.mdx already carries the
# frontmatter that says where an app's version lives and which manifests deploy
# it, and KBVE's pipeline read the same fields -- so a new app becomes syncable
# by being documented, with nothing to register here. The alternative is a
# second list of app -> manifest mappings in this tier, which would be the one
# that goes stale, because a manifest move is visible in the doc and invisible
# in a table nobody opens.
#
# POSIX sh on purpose: this runs in the CI job image, which is not guaranteed a
# bash. In-place edits go through a temp file rather than `sed -i`, which is not
# portable -- GNU sed takes the backup suffix attached, BSD sed takes it
# separate, and busybox sed takes none at all.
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
bump | release)
    [ -n "$APP" ] && [ -n "$NEW_VERSION" ] || die "usage: sync.sh $MODE <app> <version>"
    ;;
version | upstream | stamp | deploy)
    [ -n "$APP" ] || die "usage: sync.sh $MODE <app>"
    ;;
*)
    die 'usage: sync.sh {bump <app> <version>|release <app> <version>|version <app>|upstream <app>|stamp <app>|deploy <app>}'
    ;;
esac

# Run from the repo root regardless of where this was invoked, so every path a
# doc names resolves the same way it reads.
cd "$(dirname "$0")/../.."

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
[ -n "$IMAGE" ] || die "$DOC has no image:"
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

# `release` is `bump` plus the two commands that would otherwise follow it, so
# that cutting a release is one thing rather than three of which the last two
# are load-bearing and silent when forgotten: a bump that is committed but not
# pushed looks exactly like a release that happened.
#
# It refuses when the current branch has commits that have not been pushed. Several
# sessions work in this tree at once and `git push` sends all of them, so a
# release that swept somebody else's unpushed work into the same pipeline would
# be an accident with their name on it. Push deliberately, then release.
if [ "$MODE" = release ]; then
    git diff --quiet -- "$VERSION_TOML" "$DOC" ||
        die "$VERSION_TOML or $DOC already has uncommitted changes; commit or discard them first"

    BRANCH=$(git rev-parse --abbrev-ref HEAD)
    UPSTREAM=$(git rev-parse --abbrev-ref '@{upstream}' 2>/dev/null) ||
        die "$BRANCH has no upstream; push it once by hand first"

    git fetch -q "${UPSTREAM%%/*}" "${BRANCH}" || die "cannot reach $UPSTREAM"
    AHEAD=$(git rev-list --count "$UPSTREAM..HEAD")
    [ "$AHEAD" = 0 ] ||
        die "$BRANCH is $AHEAD commit(s) ahead of $UPSTREAM; push those deliberately, then release"
fi

if [ "$MODE" = bump ] || [ "$MODE" = release ]; then
    # version.toml is the trigger the CI rules watch, and the doc is what the
    # deploy half reads once the build has pushed. Both move or neither does,
    # or the two halves disagree about which version was released.
    #
    # Nothing below this runs in bump mode: the manifests keep pointing at the
    # version that is currently deployable, which is the one still running.
    edit "s|^version *= *\".*\"|version = \"$NEW_VERSION\"|" "$VERSION_TOML"
    set_doc_version "$NEW_VERSION"
    echo "version-sync: $APP bumped to $NEW_VERSION in $VERSION_TOML and $DOC"
    if [ -n "$VERSION_TARGET" ] && [ "$VERSION_TARGET" != "$VERSION_TOML" ]; then
        echo "  $VERSION_TARGET is left alone; the build stamps it"
    fi

    echo "  manifests still deploy $PREVIOUS; the deploy half repoints them once the image exists"

    [ "$MODE" = release ] || exit 0

    # Explicit paths, never `git commit -a`: parallel sessions work in this
    # tree, and a blanket stage sweeps their work into a release commit.
    RELEASED="$VERSION_TOML $DOC"

    # shellcheck disable=SC2086
    git add $RELEASED
    # shellcheck disable=SC2086
    git commit -q -m "chore($APP): $NEW_VERSION" -- $RELEASED
    git push -q "${UPSTREAM%%/*}" "$BRANCH"

    echo "version-sync: pushed chore($APP): $NEW_VERSION; CI publishes the tag and the deploy half opens the manifest request"
    exit 0
fi

# Nothing but the number, on stdout, so a CI job can assign it: the tag it
# publishes and the version the doc declares are then the same string by
# construction rather than by two sed expressions agreeing.
if [ "$MODE" = version ]; then
    [ -n "$PREVIOUS" ] || die "$DOC has no version:"
    echo "$PREVIOUS"
    exit 0
fi

# Whether this pipeline's release is still the one the deploy branch asks for: a pipeline
# builds its own commit's tree, so only the tip can say a newer bump has landed.
if [ "$MODE" = upstream ]; then
    REF=${DEPLOY_BRANCH:-dev}
    # Shallow only where the checkout already is, as CI's are: --depth on a
    # full clone makes it shallow and cuts the history off at the branch's tip.
    DEPTH=
    [ "$(git rev-parse --is-shallow-repository)" = true ] && DEPTH="--depth 1"
    # shellcheck disable=SC2086
    git fetch -q $DEPTH origin "$REF" || die "cannot fetch $REF"
    HEAD_VERSION=$(git show "FETCH_HEAD:$DOC" | front version -)
    [ -n "$HEAD_VERSION" ] || die "$DOC on $REF has no version:"
    echo "$HEAD_VERSION"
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
    edit "s|^version *= *\".*\"|version = \"$PREVIOUS\"|" "$VERSION_TOML"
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
[ -n "$VERSION" ] || die "$DOC has no version:"

# A doc names either one manifest or a list of them; both spellings exist in the
# tree already.
MANIFESTS=$(fm_of "$DOC" | awk '
    /^deployment_yaml: / { sub(/^deployment_yaml: */, ""); print; next }
    /^deployment_yamls:/ { list = 1; next }
    list && /^ *- / { sub(/^ *- */, ""); print; next }
    list && /^[^ ]/ { list = 0 }
')
[ -n "$MANIFESTS" ] || die "$DOC names no deployment_yaml"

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

# Repointing an image at a private registry is only half of what makes it
# pullable; the pod spec also needs a credential. version-sync used to write
# only the image line, which meant a manifest could be moved onto this
# workspace's registry, reported as a success, and then fail to pull forever --
# the failure surfaces as ImagePullBackOff at deploy time, far from the tool
# that caused it.
#
# So the invariant is checked here: every pod spec that carries this image must
# also carry imagePullSecrets. Checked before anything is written, so a failure
# leaves the tree untouched rather than half-edited.
#
# Structural rather than textual -- "the file mentions imagePullSecrets
# somewhere" is not enough, because a file can hold several pod specs and only
# one of them be credentialed. imagePullSecrets is a sibling of the container
# list, so the check walks up from the image line to its enclosing
# containers:/initContainers: key, takes that key's indent, finds the pod spec
# that encloses it, and requires imagePullSecrets at the same indent within it.
#
# Escape hatch for the legitimate case where the namespace's default
# ServiceAccount already carries the credential: put
#     # version-sync: no-pull-secret
# anywhere in the pod spec.
assert_pull_secrets() {
    awk -v re="$1" '
        function indent_of(s,   n) { match(s, /^ */); return RLENGTH }
        function is_blank(s) { return s ~ /^ *(#.*)?$/ }
        { line[NR] = $0 }
        END {
            for (i = 1; i <= NR; i++) {
                if (line[i] !~ re) continue

                # The container list this image sits in.
                ci = 0
                for (j = i - 1; j >= 1; j--)
                    if (line[j] ~ /^ *(initContainers|containers|ephemeralContainers): *$/) { ci = j; break }
                if (!ci) { printf "    line %d: image is not inside a container list\n", i; bad = 1; continue }
                c = indent_of(line[ci])

                # The pod spec that encloses it: nearest shallower key above.
                pi = 0
                for (j = ci - 1; j >= 1; j--)
                    if (!is_blank(line[j]) && indent_of(line[j]) < c) { pi = j; break }
                if (!pi) { printf "    line %d: no pod spec encloses this image\n", i; bad = 1; continue }
                p = indent_of(line[pi])

                if (seen[pi]) continue
                seen[pi] = 1

                # That pod spec ends where the indent returns to its own level.
                end = NR
                for (j = pi + 1; j <= NR; j++)
                    if (!is_blank(line[j]) && indent_of(line[j]) <= p) { end = j - 1; break }

                # Built as a literal prefix rather than an ERE interval,
                # because busybox awk -- which is what the alpine CI image
                # provides -- does not implement {n}. It has no %*s star width
                # in sprintf either, and an unsupported format is a parse error
                # rather than a bad string: awk never runs, exits 1, and every
                # manifest reads as uncredentialed. That failure is invisible on
                # a developer machine, where awk is BSD or GNU and both work.
                #
                # No apostrophes in this block. The whole awk program is one
                # single-quoted shell word, and one would end it here.
                want = ""
                for (k = 0; k < c; k++) want = want " "
                want = want "imagePullSecrets:"

                ok = 0
                for (j = pi + 1; j <= end; j++)
                    if (substr(line[j], 1, length(want)) == want || line[j] ~ /# *version-sync: *no-pull-secret/) { ok = 1; break }
                if (!ok) { printf "    line %d: pod spec has no imagePullSecrets\n", pi; bad = 1 }
            }
            exit bad ? 1 : 0
        }
    ' "$2"
}

uncredentialed=''
for manifest in $MANIFESTS; do
    [ -f "$manifest" ] || die "$manifest does not exist (named by $DOC)"
    out=$(assert_pull_secrets "$EMATCH" "$manifest") || uncredentialed="$uncredentialed$manifest
$out
"
done
if [ -n "$uncredentialed" ]; then
    echo "version-sync: $IMAGE is private, but these pod specs have no pull credential:" >&2
    printf '%s' "$uncredentialed" >&2
    die 'add imagePullSecrets, or they will ImagePullBackOff once repointed'
fi

for manifest in $MANIFESTS; do
    [ -f "$manifest" ] || die "$manifest does not exist (named by $DOC)"
    before=$(grep -cE "$EMATCH" "$manifest" || true)
    [ "$before" -gt 0 ] || die "$manifest has no image line for $BASE"
    edit "s|^\\( *image: \\)[^ ]*/$OWNER/\\([^ ]*/\\)\\{0,1\\}$BASE:.*\$|\\1$IMAGE:$VERSION|" "$manifest"
    echo "  $manifest -> $IMAGE:$VERSION ($before line(s))"
    changed=$((changed + before))
done

echo "version-sync: $APP at $VERSION, $changed image line(s)"
