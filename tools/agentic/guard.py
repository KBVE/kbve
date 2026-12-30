"""Judges an agent's diff before it may become a pull request: paths, size, deps, tests."""

import re
from dataclasses import dataclass, field

MAX_FILES = 8
MAX_LINES = 300

# Compared lowercased: a case-insensitive checkout writes `Kube/x` into `kube/`.
# The agents' own tooling is here too, and so is whatever runs CI or a hook: .github
# holds the workflows, the agent instructions and the owners, .husky the git hooks.
DENY_DIRS = (
    "kube/",
    "docker/",
    ".moon/",
    ".cargo/",
    ".claude/",
    ".github/",
    ".husky/",
    "tools/agent/",
    "tools/agentic/",
    "tools/agy/",
    "tools/claude/",
    "tools/codex/",
    "tools/openrouter/",
    "tools/labels/",
    "tools/hooks/",
    "crates/kbve/src/gate/",
    "services/api/gate/",
)
DENY_FILES = (
    "agents.md",
    ".mcp.json",
    ".prototools",
    "rust-toolchain.toml",
    "services/rows/src/middleware.rs",
    "services/rows/src/service/auth.rs",
    "services/metrics/src/auth.rs",
    "services/metrics/src/config.rs",
)
DENY_NAMES = (
    ".gitlab-ci.yml",
    "ci.yml",
    "moon.yml",
    "version.toml",
    "cargo.toml",
    "cargo.workspace.toml",
    "cargo.lock",
    "build.rs",
    "package.json",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "pyproject.toml",
    "uv.lock",
    "uv.toml",
    "deno.json",
    "deno.jsonc",
    "deno.lock",
)
DENY_PREFIXES = ("dockerfile", ".env", "requirements")
DENY_SEGMENTS = {"auth", "authz", "rbac", "gate"}

# The second layer, under triage.toml's list: a path that names one of these is
# refused wherever it is. Words are whole ones, for `sign` is not `design`.
DENY_WORDS = set(
    "account acl admin admission allowlist anticheat auth authn authz ban banned"
    " billing blocklist captcha checkout cheat consent cookie cors credential crypto"
    " csp csrf denylist gate header identity jwt key lobby login logout mfa middleware"
    " migrate migration oauth oidc otp passwd password pay payment payout permission"
    " fido kyc saml totp"
    " persist persistence proxy purse rbac register release role sanitize save saving"
    " secret session sign signin signout signup sqlite srp srp6 sso staff steam supa"
    " supabase sw token username vault version wallet webhook worker".split()
)
DENY_PARTS = re.compile(
    r"auth(?!or)|authori[sz]|session|cookie|passw|pass_?-?(key|phrase|code)|secret"
    r"|supabase|sign_?-?in|log_?-?in(?![a-z])|deny_?-?list|wallet|jwt|token"
    r"|permission|worker|api_?-?key|credential|(?<![a-z0-9])2fa|stripe|paypal|payment"
)
WORD = re.compile(r"[A-Z]+(?![a-z])|[A-Z]?[a-z]+")
# Whole words that only look like one of those parts, dropped before they are read.
ORDINARY = set(
    "assigning coworker designing emberstripe obsession obsessions possession"
    " possessions redesigning secretary striped stripes".split()
)
# Anything else in a path (`\`, a quote, a letter past ASCII) is refused unread.
PLAIN = re.compile(r"[A-Za-z0-9._@+\[\]() /-]+")

# Read over the whole file, so a file that handles these is refused under any name.
SENSITIVE = re.compile(
    r"\b(access|refresh|id|api|bearer|session)_?(token|key)\b|(?-i:[\"\'`]Bearer\b)|\bbearer_auth\b"
    r"|\bAuthorization\b|\bjwt\b|\bo?auth[-/:.]|\boauth|\bAuthBridge\b|supabase"
    r"|@kbve/(droid|auth)\b|document\.cookie|set-cookie|content-security-policy"
    r"|\b(shared|service)worker\b|\bsession_?storage\b|\bget_?session\b|\bsign_?in\b"
    r"|\bsigned_in\b|\bpasswords?\b|\bis_?staff\b|\bwallets?\b|\bdeny_?list\b"
    r"|\bcredentials\b|/dashboard/\w+/proxy"
    r"|\brusqlite\b|\bsteamworks\b|\bpage::token\b"
    r"|\b(crate|super)::(\w+::)*(account|admission|door|identity|payout|purse|saves"
    r"|saving|signin|steam|vault|wallet)\b"
    r"|(from|import\()\s*['\"][^'\"]*(auth|session|token|supa\b|staff)[^'\"]*['\"]",
    re.I,
)
# Where text becomes markup or a command. A test may build its page with one.
SINK = re.compile(
    r"\b(inner|outer)HTML\b|insertAdjacentHTML|document\.write|\bset:html\b"
    r"|dangerouslySetInnerHTML|\beval\s*\(|new Function\s*\(|\bCommand::new\b|\bunsafe\b"
)

GUARDED = re.compile(r"\brequire_\w+|\bStaffGate\b|\bClaims\b|\bis_staff\b")
BUDGETS = (("services/metrics/src/state.rs", re.compile(r"\ballow_")),)
TEST = re.compile(r"#\[(tokio::)?test\b|\bdef test_|\b(it|test)\s*\(")
ASSERT = re.compile(r"\bassert\w*!?\s*\(|^\s*assert\s|\bexpect\s*\(")
SKIP = re.compile(
    r"#\[ignore\b|@(unittest\.)?skip|pytest\.mark\.(skip|xfail)"
    r"|\b(it|test|describe)\.(skip|todo|only)\b|\bx(it|test|describe)\s*\("
)
TEST_PATH = re.compile(
    r"(^|/)(tests?|__tests__)/|(^|/)test_[^/]*$|_test\.[^/]*$|\.(test|spec)\.[^/]*$"
)


@dataclass
class File:
    paths: list
    added: list = field(default_factory=list)
    removed: list = field(default_factory=list)
    deleted: bool = False
    symlink: bool = False
    opaque: bool = False


def git_paths(rest):
    n = (len(rest) - 5) // 2
    path = rest[2 : 2 + n]
    return [path] if rest == f"a/{path} b/{path}" else []


def files(diff):
    """The files of a `git diff` with a/ b/ prefixes; an odd header yields no path."""
    out, hunk = [], False
    for line in diff.split("\n"):
        if line.startswith("diff --git "):
            out.append(File(git_paths(line[len("diff --git ") :])))
            hunk = False
        elif not out:
            continue
        elif hunk:
            if line.startswith("+"):
                out[-1].added.append(line[1:])
            elif line.startswith("-"):
                out[-1].removed.append(line[1:])
        elif line.startswith("@@"):
            hunk = True
        elif line.startswith(("rename from ", "rename to ", "copy from ", "copy to ")):
            out[-1].paths.append(line.split(" ", 2)[2])
        elif line.startswith("deleted file mode"):
            out[-1].deleted = True
        elif line.endswith(" 120000"):
            out[-1].symlink = True
        elif line.endswith(" 160000") or line.startswith(
            ("Binary files ", "GIT binary patch")
        ):
            out[-1].opaque = True
    return out


def within(path, globs):
    """A glob's `*` stays in its directory, so a new one is refused; `**` crosses."""
    return any(
        re.fullmatch(
            "".join(
                {"**": ".*", "*": "[^/]*"}.get(x) or re.escape(x)
                for x in re.split(r"(\*\*|\*)", g)
            ),
            path,
        )
        for g in globs
    )


def readable(path):
    return bool(PLAIN.fullmatch(path)) and not {"", ".", ".."} & set(path.split("/"))


def named_sensitive(path):
    path = WORD.sub(lambda m: " " if m[0].lower() in ORDINARY else m[0], path)
    words = {w.lower() for w in WORD.findall(path)}
    return bool(
        DENY_WORDS & (words | {w.removesuffix("s") for w in words})
        or DENY_PARTS.search(path.lower())
    )


def sensitive(text):
    """What in a file's text puts it out of the loop's reach, or None."""
    m = SENSITIVE.search(text)
    return m and m[0]


def denied(path):
    p = path.lower()
    parts = p.split("/")
    name = parts[-1]
    return (
        p in DENY_FILES
        or p.startswith(DENY_DIRS)
        or name in DENY_NAMES
        or name.startswith(DENY_PREFIXES)
        or named_sensitive(path)
        or bool({*parts[:-1], name.split(".")[0]} & DENY_SEGMENTS)
    )


def tests(lines, pattern=TEST):
    return sum(1 for line in lines if pattern.search(line))


def findings(diff, allowed):
    """Every reason the diff fails, empty if none."""
    changed = files(diff)
    out = []
    lines = sum(len(f.added) + len(f.removed) for f in changed)
    if len(changed) > MAX_FILES:
        out.append(f"{len(changed)} files changed, the cap is {MAX_FILES}")
    if lines > MAX_LINES:
        out.append(f"{lines} lines changed, the cap is {MAX_LINES}")
    for f in changed:
        if not f.paths or not all(readable(p) for p in f.paths):
            out.append("a diff header names a path the guard cannot read")
            continue
        name = f.paths[-1]
        for p in f.paths:
            if denied(p):
                out.append(f"{p}: on the deny list")
            elif not within(p, allowed):
                out.append(f"{p}: outside the project's allowed paths")
        if any(GUARDED.search(line) for line in f.added + f.removed):
            out.append(f"{name}: touches an auth check")
        if not TEST_PATH.search(name) and any(
            SINK.search(line) for line in f.added + f.removed
        ):
            out.append(f"{name}: touches raw markup, a shell command or unsafe code")
        for path, pattern in BUDGETS:
            if path in f.paths and any(pattern.search(x) for x in f.added + f.removed):
                out.append(f"{name}: touches an ingest limit")
        if tests(f.removed) > tests(f.added):
            out.append(f"{name}: removes a test")
        if tests(f.removed, ASSERT) > tests(f.added, ASSERT):
            out.append(f"{name}: removes an assertion")
        if any(SKIP.search(line) for line in f.added):
            out.append(f"{name}: skips or narrows tests")
        if f.deleted and TEST_PATH.search(name):
            out.append(f"{name}: deletes a test file")
        if f.symlink:
            out.append(f"{name}: changes a symlink")
        if f.opaque:
            out.append(f"{name}: a binary or submodule change the guard cannot read")
    return out
