"""Just enough wikitext to read an ``{{Infobox entity}}`` and the lines under it."""

from __future__ import annotations

import re


def template(text: str, name: str) -> str | None:
    """The body of the first ``{{name ...}}``, braces balanced, or None."""
    m = re.search(r"\{\{\s*" + re.escape(name) + r"\s*[|}\n]", text, re.IGNORECASE)
    if not m:
        return None
    depth, i = 0, m.start()
    while i < len(text) - 1:
        pair = text[i:i + 2]
        if pair == "{{":
            depth += 1
            i += 2
            continue
        if pair == "}}":
            depth -= 1
            i += 2
            if depth == 0:
                return text[m.start() + 2:i - 2]
            continue
        i += 1
    return None


def split_top(body: str, sep: str = "|") -> list[str]:
    """Split on ``sep`` where it is not inside ``{{ }}`` or ``[[ ]]``."""
    parts, depth, start, i = [], 0, 0, 0
    while i < len(body):
        pair = body[i:i + 2]
        if pair in ("{{", "[["):
            depth += 1
            i += 2
            continue
        if pair in ("}}", "]]"):
            depth = max(0, depth - 1)
            i += 2
            continue
        if body[i] == sep and depth == 0:
            parts.append(body[start:i])
            start = i + 1
        i += 1
    parts.append(body[start:])
    return parts


def params(body: str) -> dict[str, str]:
    """Named parameters of a template body; positional ones are dropped."""
    out: dict[str, str] = {}
    for part in split_top(body)[1:]:
        if "=" in part:
            key, _, value = part.partition("=")
            out[key.strip()] = value.strip()
    return out


def positional(body: str) -> list[str]:
    return [p.strip() for p in split_top(body)[1:] if "=" not in p]


def strip_refs(text: str) -> str:
    text = re.sub(r"<ref[^>/]*/>", "", text)
    return re.sub(r"<ref[^>]*>.*?</ref>", "", text, flags=re.DOTALL)


def lines(text: str) -> list[str]:
    """A field's lines, split on ``<br>`` and newlines."""
    text = re.sub(r"<br\s*/?>", "\n", strip_refs(text), flags=re.IGNORECASE)
    text = re.sub(r"(<hr\s*/?>)", r"\n\1\n", text, flags=re.IGNORECASE)
    return [ln.strip() for ln in text.split("\n") if ln.strip()]


def plain(text: str) -> str:
    """Readable text: links to their label, templates to their last argument, markup gone."""
    text = strip_refs(text)
    text = re.sub(r"\[\[(?:File|Image):[^\[\]]*\]\]|\{\{\s*Animate\s*\|[^{}]*\}\}", "", text, flags=re.IGNORECASE)
    text = re.sub(r"<br\s*/?>", " ", text, flags=re.IGNORECASE)
    text = re.sub(r"<[^>]+>", "", text)
    for _ in range(5):
        text = re.sub(r"\[\[(?:[^\]|]*\|)?([^\]]*)\]\]", r"\1", text)
        text = re.sub(r"\{\{[^{}]*\}\}", lambda m: _template_text(m.group(0)), text)
    text = text.replace("'''", "").replace("''", "")
    return re.sub(r"\s+", " ", text).strip()


def _template_text(t: str) -> str:
    args = [a for a in positional(t[2:-2]) if a]
    return args[-1] if args else ""


def first_paragraph(text: str, infobox: str = "Infobox entity") -> str:
    """The wikitext of the paragraph that follows the infobox."""
    body = template(text, infobox)
    rest = text[text.find(body) + len(body) + 2:] if body else text
    for para in re.split(r"\n\s*\n", rest):
        para = "\n".join(ln for ln in para.split("\n") if not ln.lstrip().startswith(("{{", "[[File:", "__")))
        if para.strip() and not para.lstrip().startswith("="):
            return para.strip()
    return ""
