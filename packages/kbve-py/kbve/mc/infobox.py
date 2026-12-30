"""Facts from a mob's wiki page, Java Edition only. A value the page does not
state plainly comes back as None rather than a guess."""

from __future__ import annotations

import re
from dataclasses import dataclass, field

from . import wikitext as w

DIFFICULTIES = ("easy", "normal", "hard")
_DIFFICULTY = re.compile(r"^(easy|normal|hard)(?:\s*(?:and|&)\s*(normal|hard))?\s*:\s*(.*)$", re.IGNORECASE)
_HP = re.compile(r"\{\{\s*(?:hp|health|armor)\s*\|\s*([0-9.]+)[^{}]*\}\}", re.IGNORECASE)
_RANGE = re.compile(r"^\s*(\{\{[^{}]+\}\})\s*(?:-|–|to)\s*(\{\{[^{}]+\}\})\s*,?\s*$")
_HEADER = re.compile(r"^'''(.+?)(?:'''\s*(.*))?$")
_JAVA = re.compile(r"\{\{\s*(?:IN\s*\|\s*Java|JE)\s*\}\}", re.IGNORECASE)
_BEDROCK = re.compile(r"\{\{\s*(?:IN\s*\|\s*Bedrock|BE)\s*\}\}", re.IGNORECASE)
_ONLY_BE = re.compile(r"\{\{\s*only\s*\|\s*(?:be|bedrock)\b[^{}]*\}\}", re.IGNORECASE)
_UNTIL = re.compile(r"\{\{\s*until\s*\|\s*([^|{}]+)[^{}]*\}\}", re.IGNORECASE)
_UPCOMING = re.compile(r"\{\{\s*upcoming\s*\|\s*([^|{}]+)[^{}]*\}\}", re.IGNORECASE)
_NOTICES = re.compile(
    r"\{\{\s*(?:only|IN|until|upcoming|info needed|more info|verify|citation needed|cn|needs testing)\b[^{}]*\}\}",
    re.IGNORECASE,
)


@dataclass(frozen=True)
class Release:
    """The names the wiki gives the release the server runs, e.g. 1.21.11 and its drop."""

    version: str
    names: tuple[str, ...] = ()

    def is_this(self, label: str) -> bool:
        label = label.strip().lower()
        own = {self.version.lower(), f"je {self.version}".lower(), f"java edition {self.version}".lower()}
        return label in own or label in {n.lower() for n in self.names}

    def holds(self, line: str) -> bool:
        """Whether a line of the page describes this release's Java Edition."""
        if _ONLY_BE.search(line):
            return False
        for m in _UNTIL.finditer(line):
            if self.is_this(m.group(1)) or m.group(1).strip().lower().startswith(("be ", "bedrock")):
                return False
        for m in _UPCOMING.finditer(line):
            if not self.is_this(m.group(1)):
                return False
        return True


@dataclass
class Attack:
    kind: str
    spans: dict[str, tuple[float, float]] = field(default_factory=dict)


def number(v: float) -> int | float:
    return int(v) if float(v).is_integer() else v


def _hp_values(text: str) -> list[float]:
    return [float(v) for v in _HP.findall(text)]


def java_lines(text: str, release: Release) -> list[str]:
    """A field's lines with Bedrock-only sections and lines dropped."""
    out, bedrock = [], False
    for ln in w.lines(text):
        if _BEDROCK.search(ln) and ln.startswith("'''"):
            bedrock = True
            continue
        if _JAVA.search(ln) and ln.startswith("'''") and not w.plain(_JAVA.sub("", ln)).strip(" :"):
            bedrock = False
            continue
        if bedrock and (ln.startswith("'''") or ln.lower().startswith("<hr")):
            bedrock = False
        if not bedrock and not release.holds(ln):
            bedrock = ln.startswith("'''") or w.plain(_NOTICES.sub("", ln)).rstrip().endswith(":")
            continue
        if bedrock:
            continue
        out.append(_NOTICES.sub("", ln).strip())
    return [ln for ln in out if ln]


def single_value(text: str, release: Release) -> tuple[float, float] | None:
    """One stated value or one ``A to B`` range; anything with more parts is None."""
    kept = java_lines(text, release)
    stated = [ln for ln in kept if _hp_values(ln)]
    if len(stated) != 1 or any(_HEADER.match(ln) for ln in kept):
        return None
    line = stated[0]
    values = _hp_values(line)
    if len(values) == 1 and not _HEADER.match(line):
        return values[0], values[0]
    if len(values) == 2 and _RANGE.match(line):
        return values[0], values[1]
    return None


def bare_number(text: str, release: Release) -> float | None:
    kept = java_lines(re.sub(r"<!--.*?-->", "", text, flags=re.DOTALL).replace("-->", ""), release)
    if len(kept) == 1 and re.fullmatch(r"[0-9]*\.?[0-9]+", kept[0]):
        return float(kept[0])
    return None


def percent(text: str, release: Release) -> float | None:
    kept = java_lines(text, release)
    if len(kept) == 1:
        m = re.fullmatch(r"([0-9.]+)\s*%", kept[0])
        if m:
            return round(float(m.group(1)) / 100, 4)
    return None


def attacks(text: str, release: Release) -> list[Attack]:
    """Per-difficulty damage, one Attack per labelled block. Lines without a
    difficulty (rates, effects, special cases) are not read."""
    out: list[Attack] = []
    header, weapon = "", ""
    current: Attack | None = None

    def start() -> Attack:
        kind = ": ".join(p for p in (header, weapon) if p) or "attack"
        return Attack(kind)

    lines = java_lines(text, release)
    i = 0
    while i < len(lines):
        ln = lines[i]
        i += 1
        if ln.lower().startswith("<hr"):
            header, weapon, current = "", "", None
            continue
        m = _HEADER.match(ln)
        if m and not _hp_values(ln):
            header, weapon, current = w.plain(m.group(1)).rstrip(":").strip().lower(), "", None
            continue
        if not _hp_values(ln) and ln.rstrip().endswith(":") and not _DIFFICULTY.match(ln):
            label = w.plain(ln).rstrip(":").strip().lower()
            if re.search(r"\{\{\s*ItemLink", ln, re.IGNORECASE):
                weapon, current = label, None
            continue
        d = _DIFFICULTY.match(ln)
        if not d:
            continue
        rest = d.group(3).strip()
        if not rest and i < len(lines):
            rest = lines[i]
            i += 1
        values = _hp_values(rest)
        leftover = w.plain(_HP.sub("", rest)).strip(" ,")
        if leftover not in ("", "-", "–", "to") or not values or len(values) > 2:
            continue
        span = (values[0], values[-1])
        names = [d.group(1).lower()] + ([d.group(2).lower()] if d.group(2) else [])
        if current is None or any(n in current.spans for n in names):
            current = start()
            out.append(current)
        for n in names:
            current.spans[n] = span
    return [a for a in out if a.spans]


def kind(behavior: str, intro: str) -> str:
    if re.search(r"\[\[\s*boss mob", intro, re.IGNORECASE):
        return "boss"
    text = w.plain(behavior).lower()
    if "neutral" in text:
        return "neutral"
    first = re.match(r"\s*(hostile|passive)", text)
    return first.group(1) if first else "neutral"


def behavior_text(text: str, release: Release) -> str:
    return w.plain(" ".join(java_lines(text, release)))


_LINK_NAME = re.compile(r"\{\{\s*(drop|ItemLink|BlockLink|BiomeLink|EntityLink)\s*\|([^{}]*)\}\}", re.IGNORECASE)


def linked(text: str, release: Release, kinds: tuple[str, ...]) -> list[str]:
    """Names linked by the given templates, in order, from lines this release holds.
    A link that names a group (``id=``) rather than one thing is skipped."""
    out: list[str] = []
    for ln in w.lines(text):
        if not release.holds(ln):
            continue
        for m in _LINK_NAME.finditer(ln):
            tpl = m.group(1).lower()
            args = w.split_top("x|" + m.group(2))[1:]
            pos = [a.strip() for a in args if "=" not in a]
            named = dict(a.split("=", 1) for a in args if "=" in a)
            if "id" in named:
                continue
            if tpl == "drop":
                if len(pos) < 2 or pos[0].lower() not in ("item", "block"):
                    continue
                name = pos[1]
            else:
                name = pos[0] if pos else ""
            if tpl in kinds and name and name not in out:
                out.append(name)
    return out


@dataclass
class Drop:
    name: str
    count: tuple[float, float] | None
    condition: str | None


_BUILTIN_NOTES = {
    "player": "killed by a player",
    "player_or_pet": "killed by a player or tamed wolf",
    "burn": "killed while on fire",
    "not_burn": "not killed while on fire",
    "not_burn_or_fire_aspect": "not killed while on fire or with Fire Aspect",
    "charged_creeper": "killed by a charged creeper",
}


def drops(content: str, release: Release) -> list[Drop]:
    """``{{DropLine}}`` rows of the page's Drops section, Java rows only."""
    m = re.search(r"(?:^|\n)==\s*Drops\s*==\s*\n(.*?)(?=\n==[^=]|\Z)", content, re.DOTALL)
    if not m:
        return []
    section, out = m.group(1), []
    pos = 0
    while True:
        body = w.template(section[pos:], "DropTable")
        if body is None:
            break
        pos = section.find(body, pos) + len(body)
        table = w.params(body)
        notes = _note_table(table.get("notes", ""))
        for part in w.split_top(body)[1:]:
            line = w.template(part, "DropLine")
            if line is None:
                continue
            p = w.params(line)
            if p.get("edition", "java").lower() not in ("java", "je"):
                continue
            keys = [k.strip() for k in p.get("notes", "").split(",") if k.strip()]
            texts, keep = [], True
            for key in keys:
                text = notes.get(key, _BUILTIN_NOTES.get(key, key.replace("_", " ")))
                if not release.holds(text):
                    keep = False
                    break
                text = w.plain(_NOTICES.sub("", text)).strip()
                if text:
                    texts.append(text.rstrip("."))
            if not keep or not p.get("name"):
                continue
            chance = _chance(p.get("dropchance"))
            if chance:
                texts.append(chance)
            out.append(Drop(p["name"].strip(), _quantity(p.get("quantity")), "; ".join(texts) or None))
    return out


def _note_table(text: str) -> dict[str, str]:
    notes: dict[str, str] = {}
    for ln in text.split("\n"):
        m = re.match(r"\s*(\w+)(?:\.(\w+))?\s*(=>|=)\s*(.+?)\s*$", ln)
        if not m or (m.group(2) or "java").lower() not in ("java", "je"):
            continue
        key, arrow, value = m.group(1), m.group(3), m.group(4)
        if arrow == "=>":
            value = notes.get(value, _BUILTIN_NOTES.get(value, value.replace("_", " ")))
        notes[key] = value
    return notes


def _chance(text: str | None) -> str | None:
    if not text:
        return None
    m = re.fullmatch(r"\s*([0-9.]+)\s*(%?)\s*", text)
    if not m:
        return None
    value = float(m.group(1)) * (1 if m.group(2) else 100)
    return f"{round(value, 4):g}% chance"


def _quantity(text: str | None) -> tuple[float, float] | None:
    if not text:
        return None
    m = re.fullmatch(r"\s*(-?[0-9.]+)\s*(?:-\s*(-?[0-9.]+))?\s*", text)
    if not m:
        return None
    lo = float(m.group(1))
    hi = float(m.group(2)) if m.group(2) else lo
    return max(0.0, lo), hi
