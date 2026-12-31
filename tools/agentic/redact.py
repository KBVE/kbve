"""Takes credentials out of text and leaves the rest readable.

The rules are written twice, here and in `services/metrics/src/redact.rs`, where they are
explained: change both. That file is not in every checkout, so test_redact compares the two
only where it is present.
"""

import re
from string import ascii_lowercase

REDACTED = "[redacted]"

SEP = r"""["'\\]*[ \t]*(?:=>|:=|=+|:|%3[DdN])[ \t]*(?:Some\()?"""
VALUE = (
    r"""(?:\\+"[^"]*"?|"(?:[^"\\]|\\.)*"?|'(?:[^'\\]|\\.)*'?|\[[^\]]*\]?"""
    r"""|[^\s&"':][^\s&"']*)"""
)
KEYS = (
    "api|access|private|secret|signing|encryption|service|master|auth|client|account|ssh"
    "|deploy|license|anon|role|webhook"
)
NAME = (
    r"(?:token|secret|passw(?:or)?d|passphrase|pass|pwd|credential|cookie|(?:"
    + KEYS + r")[_-]?key)s?(?:_[a-z0-9_]*)?"
)

RULES = [
    re.compile(rule, re.A)
    for rule in (
        r"(?s)()-----BEGIN [A-Z0-9 ]*PRIVATE KEY.*?(?:-----END [A-Z0-9 ]*-----|\Z)",
        r"""(://)[^\s/"']*@""",
        r"""(://)[^\s/:@"']+:[^\s/@"']*[^\s/@"'0-9][^\s/@"']*/[^\s@"']*@""",
        r"""((?:^|[\s"'=(]))[^\s:/@"'=(]+:[^\s/@"']+@(?:tcp\(|localhost|[A-Za-z0-9_-]+\.)""",
        r"(?i)(authorization" + SEP + r"""(?:\[?["'\\]+)?)"""
        r"""(?:(?:basic|bearer|token|digest|negotiate|bot|apikey)[ \t]+[^\s"',\\]+"""
        r"""|[^\s"',\\:][^\s"',\\]*(?:[ \t]+[^\s"',\\]{8,})?)""",
        "(?i)(" + NAME + SEP + ")" + VALUE,
        r"""(?i)(\bauth(?:=|["'\\]+[ \t]*:[ \t]*))""" + VALUE,
        r"(?i)(--[a-z-]*(?:token|secret|password|key)[ \t]+)[^\s-]\S*",
        r"(?i)([?&;](?:[a-z0-9_.-]*[_.-])?"
        r"(?:key|sig|signature|credential|code|jwt|session|sid|otp|hash)=)"
        r"""[^\s&"']+""",
        r"(?i)(\bbearer[ \t]+)[a-z0-9._~+/=<>-]{6,}",
        r"(\b(?:[Bb]asic|BASIC)[ \t]+)[A-Za-z0-9+/]*[A-Z0-9=][A-Za-z0-9+/=]{5,}",
        r"()(?:eyJ|gl(?:pat|dt|rtr?|cbt|ptt|ft|imt|agent|oas|soat|ffct|wt)-|GR1348941"
        r"|gh[opusr]_|github_pat_|[sr]k_(?:live|test)_|xox[a-z]-|dop_v1_|whsec_)"
        r"(?:<id>|[A-Za-z0-9_.~+=-]){4,}",
        r"((?:^|[^A-Za-z0-9]))[sr]k-(?:<id>|[A-Za-z0-9_.~+=-]){8,}",
        r"()(?:(?:npm_|hf_)[A-Za-z0-9]{20,}|pypi-[A-Za-z0-9_-]{20,}"
        r"|(?:AKIA|ASIA)[A-Z0-9]{8,}|AIza[A-Za-z0-9_-]{10,})",
    )
]
OPAQUE = [
    re.compile(rule)
    for rule in (
        r"""((?:[?&;#]|\\u(?:0026|N))(?:[^\s=&?;#/"'\\]+=)?)((?:<id>|[^\s&?;#"'()<>\\]){12,})""",
        r"(/)((?:<id>|[A-Za-z0-9_~+=.:%@-]){12,})",
        "(?i)(" + NAME + SEP + r"""(?:\[redacted\])?\r?\n[ \t]*(?:-[ \t]+)?["']?)([^\s"']{12,})""",
    )
]
# The rules know only a space and a tab between a name and its value.
SPACE = re.compile(r"[^\S\n\r\t]")
HEX = re.compile(r"[0-9a-f]+|[0-9A-F]+")
TURN = re.compile(r"(?=[0-9][A-Za-z]|[A-Za-z][0-9]|[a-z][A-Z])")
UNSEEN = re.compile(
    r"[\u034f\u115f\u1160\u17b4\u17b5\u180b-\u180f\u2065\u3164\ufe00-\ufe0f\uffa0\ufff0-\ufff8"
    r"\U000e0000-\U000e0fff]"
)
# The suffixes of a pod whose name was cut to fit. Only a long name is cut.
CUT = re.compile(r"([a-z0-9N-]{30,})-[bcdfghjklmnpqrstvwxz2456789N]{12,15}\b")
KNOWN = re.compile(
    r"k8s|(?:instance-manager-[0-9a-f]{32}"
    r"|[.-][A-Za-z0-9_-]{4,8}\.[a-z0-9]{2,5})\b"
)
# The 250 commonest letter pairs of an English word list and of this repo's file names, by first
# letter, and the 15 commonest German ones they lack, from the words of macOS's translations.
PAIRS = (
    "bcdefghiklmnprstuvwy aeilopruv aehiklortuy aeiloruxy abcdefghilmnoprstuvwx "
    "aefilortu aeghilnorsu aeilnortuy abcdefglmnoprstvz - abeiotu "
    "adeilotuy abdeilmopu acdefgiknostuz abcdfgiklmnoprstuvw aehilnoprstu lu "
    "abcdegiklmnoprstuy acehiklmopqstu acefhilorstuyz abcdefgilmnprst aei "
    "aeino - alps eu"
)
COMMON = {a + b for a, row in zip(ascii_lowercase, PAIRS.split()) for b in row}


def unlike_words(run):
    """Whether at least three pairs of neighbours, and three in ten, are rare in words."""
    if not re.search("[0-9]", run):
        run = run.replace("N", "0")
    pairs = odd = 0
    for a, b in zip(run, run[1:]):
        if not (a.isalnum() and b.isalnum()) or (a.islower() and b.isupper()):
            continue
        pairs += 1
        if a.isdigit() != b.isdigit() or (a.isalpha() and (a + b).lower() not in COMMON):
            odd += 1
    return odd >= 3 and odd * 10 >= pairs * 3


def random(run):
    """Whether a run of letters and digits is a key rather than words or an id."""
    masked = run.replace("N", "0")
    if len(run) < 12 or masked.isdigit():
        return False
    if HEX.fullmatch(masked) and not masked.isalpha():
        return len(run) >= 20 and len(run) not in (40, 64)
    if len(run) < 16:
        return not masked.isalpha() and len(TURN.findall(masked)) >= 5
    return unlike_words(run)


def random_parts(part):
    """Whether a run is random, or the parts between `-` and `_` are when read as one."""
    joined = len(part) >= 16 and re.search("[a-z]", part) and re.search("[A-MO-Z]", part)
    return bool(joined and unlike_words(part)) or any(map(random, re.split("[-_]", part)))


def opaque(match):
    judged = KNOWN.sub("", CUT.sub(r"\1", match[2]))
    found = any(map(random_parts, re.split(r"[^A-Za-z0-9_-]", judged)))
    return f"{match[1]}{REDACTED}" if found else match[0]


def redact(text):
    """Run it on the whole text: a credential cut short may no longer look like one."""
    text = SPACE.sub(" ", UNSEEN.sub("", text))
    for rule in RULES:
        text = rule.sub(rf"\g<1>{REDACTED}", text)
    for rule in OPAQUE:
        text = rule.sub(opaque, text)
    return text
