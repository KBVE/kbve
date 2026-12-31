"""Diffs the ROWS plugin's REST calls (C++) against services/rows (axum, serde)."""

import json
import re
from dataclasses import dataclass
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
PLUGIN = REPO / "unreal/KBVEROWS/Source/ROWS"
SERVER = REPO / "services/rows/src"
SHARED = ("models.rs", "error.rs")

STRING = r'"(?:\\.|[^"\\])*"'


class ContractError(Exception):
    """Source this reader cannot follow: extend the reader rather than skip the call."""


def strip_comments(src):
    token = STRING + r"|'\"'|//[^\n]*|/\*.*?\*/"
    return re.sub(token, lambda m: m[0] if m[0][0] in "\"'" else " ", src, flags=re.S)


def closing(src, start):
    """Index just past the bracket that matches the one at `start`."""
    depth = 0
    for m in re.compile(STRING + r"|'.'|[(\[{]|[)\]}]", re.S).finditer(src, start):
        if m[0] in "([{":
            depth += 1
        elif m[0] in ")]}":
            depth -= 1
            if depth == 0:
                return m.end()
    raise ContractError(f"unbalanced brackets from: {src[start:start + 60]!r}")


def load(root, pattern):
    return {str(p.relative_to(root)): p.read_text(encoding="utf-8") for p in sorted(root.glob(pattern))}


def plugin_sources():
    return {**load(PLUGIN, "Public/*.h"), **load(PLUGIN, "Private/*.cpp")}


def server_sources():
    return {**load(SERVER, "rest/*.rs"), **{f: (SERVER / f).read_text(encoding="utf-8") for f in SHARED}}


# --- plugin -----------------------------------------------------------------


@dataclass
class Call:
    endpoint: str
    sends: dict  # key -> nested dict, or None for a scalar
    reads: set
    array: bool
    checks_envelope: bool


def standardize_case(name):
    """FJsonObjectConverter::StandardizeCase: UserSessionGUID goes out as userSessionGUId."""
    return (name[0].lower() + name[1:]).replace("ID", "Id")


def ustructs(sources):
    out = {}
    for src in sources.values():
        for m in re.finditer(r"USTRUCT\([^)]*\)\s*struct\s+(?:\w+_API\s+)?(\w+)\s*\{", src):
            body = src[m.end() - 1 : closing(src, m.end() - 1)]
            out[m[1]] = re.findall(r"UPROPERTY\([^)]*\)\s*[\w<>:]+\s+(\w+)\s*(?:=|;)", body)
    return out


def cpp_functions(sources):
    out = {}
    for name, src in sources.items():
        if not name.endswith(".cpp"):
            continue
        for m in re.finditer(r"^[\w&*<> ]+?(\w+::\w+)\(", src, re.M):
            brace = re.compile(r"[\s\w]*\{").match(src, closing(src, m.end() - 1))
            if brace:
                out[m[1]] = src[brace.end() - 1 : closing(src, brace.end() - 1)]
    return out


def struct_var(args, body, structs):
    """The USTRUCT type of the one argument that is a local of a known struct."""
    types = []
    for var in re.findall(r"\w+", args):
        declared = re.search(rf"\b(F\w+)\s+{var}\s*;", body)
        if declared and declared[1] in structs:
            types.append(declared[1])
    if len(types) != 1:
        raise ContractError(f"cannot tell which struct ({args}) converts")
    return types[0]


def shape_of(value):
    return {k: shape_of(v) if isinstance(v, dict) else None for k, v in value.items()}


def sent_keys(body, structs):
    fields, nested = {}, {}
    for var, key in re.findall(r'\b(\w+)->Set\w+Field\(\s*TEXT\("([^"]+)"\)', body):
        fields.setdefault(var, {})[key] = None
    for var, key, inner in re.findall(r'\b(\w+)->SetObjectField\(\s*TEXT\("([^"]+)"\),\s*(\w+)\s*\)', body):
        nested[var, key] = inner
    for (var, key), inner in nested.items():
        fields[var][key] = fields[inner]

    shapes = [keys for var, keys in fields.items() if var not in nested.values()]
    for args in re.findall(r"UStructToJsonObjectString\(([^;]*)\);", body):
        shapes.append({standardize_case(p): None for p in structs[struct_var(args, body, structs)]})
    for raw in re.findall(r'TEXT\("(\{\\"(?:\\.|[^"\\])*)"\)', body):
        shapes.append(shape_of(json.loads(raw.replace('\\"', '"').replace("%s", "").replace("%d", "0"))))
    if len(shapes) != 1:
        raise ContractError(f"expected one request body, found {len(shapes)}")
    return shapes[0]


def plugin_calls(sources):
    sources = {n: strip_comments(s) for n, s in sources.items()}
    structs, functions = ustructs(sources), cpp_functions(sources)
    parser = functions.get("UROWSSubsystem::ParseJsonResponse", "")
    envelope = 'TryGetBoolField(TEXT("success")' in parser

    calls = []
    for name, body in functions.items():
        for post in re.finditer(r"->PostRequest\(", body):
            args = body[post.start() : closing(body, post.end() - 1)]
            endpoint = re.search(r'TEXT\("(api/[^"]+)"\)', args)
            callback = re.search(r"&(\w+::\w+)", args)
            if not endpoint or not callback or callback[1] not in functions:
                raise ContractError(f"{name}: PostRequest without a literal endpoint and a known handler")
            handler = functions[callback[1]]
            reads = set(re.findall(r'->(?:Try)?Get\w+Field\(\s*TEXT\("([^"]+)"\)', handler))
            for conv in re.findall(r"JsonObjectTo(?:U)?Struct\(([^;{]*)\)", handler):
                reads.update(structs[struct_var(conv, handler, structs)])
            calls.append(
                Call(
                    endpoint="/" + endpoint[1],
                    sends=sent_keys(body, structs),
                    reads=reads,
                    array="->ParseJsonArrayResponse(" in handler,
                    checks_envelope=envelope and "->ParseJsonResponse(" in handler,
                )
            )
    named = sum(len(re.findall(r'TEXT\("/?api/', s)) for s in sources.values())
    if len(calls) != named:
        raise ContractError(f"read {len(calls)} calls but the plugin names {named} endpoints")
    return calls


# --- server -----------------------------------------------------------------


@dataclass
class Field:
    names: list
    required: bool
    flatten: bool
    type: str


@dataclass
class Route:
    request: list  # the DTO's fields; None when the handler takes no JSON body
    array: bool
    response: set
    structs: dict


def rename(name, rule):
    if rule is None:
        return name
    if rule not in ("camelCase", "PascalCase"):
        raise ContractError(f"serde rename_all = {rule!r} is not handled")
    pascal = "".join(w[:1].upper() + w[1:] for w in name.split("_"))
    return pascal if rule == "PascalCase" else pascal[:1].lower() + pascal[1:]


def serde_attrs(attrs):
    return " ".join(re.findall(r"#\[serde\((.*?)\)\]", attrs, re.S))


ATTRS = r"((?:#\[(?:[^\[\]]|\[[^\]]*\])*\]\s*)*)"
VIS = r"(?:pub(?:\(\w+\))?\s+)?"


def rust_structs(src):
    out = {}
    for m in re.finditer(ATTRS + VIS + r"struct\s+(\w+)(?:<[^>]*>)?\s*\{", src):
        rule = re.search(r'rename_all\s*=\s*"(\w+)"', serde_attrs(m[1]))
        body = src[m.end() : closing(src, m.end() - 1) - 1]
        fields = []
        for f in re.finditer(ATTRS + VIS + r"(\w+)\s*:\s*([^,{}]+),", body):
            serde, ty = serde_attrs(f[1]), f[3].strip()
            name = re.search(r'\brename\s*=\s*"([^"]+)"', serde)
            names = [name[1] if name else rename(f[2], rule and rule[1])]
            names += re.findall(r'\balias\s*=\s*"([^"]+)"', serde)
            required = not ty.startswith("Option<") and not re.search(r"\bdefault\b", serde)
            fields.append(Field(names, required, bool(re.search(r"\bflatten\b", serde)), ty))
        out[m[2]] = fields
    return out


def rust_functions(src):
    """name -> (parameters, return type, body)"""
    out = {}
    for m in re.finditer(r"\bfn\s+(\w+)\s*\(", src):
        params = closing(src, m.end() - 1)
        brace = src.index("{", params)
        out[m[1]] = (src[m.end() : params], src[params:brace], src[brace : closing(src, brace)])
    return out


def response_keys(returns, body, structs):
    """(is the body an array, the keys it can carry)"""
    ty = re.sub(r"\s+", "", returns).removeprefix("->")
    if not ty.startswith(("Json<", "ApiResult<")):
        return False, set()
    inner = ty[ty.index("<") + 1 : -1]
    array = inner.startswith("Vec<")
    while inner.startswith(("Vec<", "Option<")):
        inner = inner[inner.index("<") + 1 : -1]
    leaf = inner.split("::")[-1]
    if leaf != "Value":
        return array, {f.names[0] for f in structs.get(leaf, [])}
    keys = set()
    for m in re.finditer(r"json!\(", body):
        keys.update(re.findall(r'"(\w+)"\s*:', body[m.end() : closing(body, m.end() - 1)]))
    return array, keys


def server_routes(sources):
    sources = {n: strip_comments(s) for n, s in sources.items()}
    shared = {}
    for name in SHARED:
        shared.update(rust_structs(sources[name]))

    routes = {}
    for name, src in sources.items():
        if name in SHARED:
            continue
        structs, functions = {**shared, **rust_structs(src)}, rust_functions(src)
        for m in re.finditer(r"\.route\(", src):
            args = src[m.end() : closing(src, m.end() - 1) - 1]
            path = re.match(r'\s*"([^"]+)"', args)
            post = re.search(r"\bpost\((\w+)\)", args)
            if not path or not post:
                continue
            params, returns, body = functions[post[1]]
            dto = re.search(r"\bJson<(\w+)>", params)
            array, keys = response_keys(returns, body, structs)
            routes[path[1]] = Route(structs[dto[1]] if dto else None, array, keys, structs)
    return routes


# --- diff -------------------------------------------------------------------


def diff_request(sent, fields, structs, prefix=""):
    by_name = {n: f for f in fields for n in f.names}
    open_ended = any(f.flatten for f in fields)
    problems = []
    for key, inner in sent.items():
        target = by_name.get(key)
        if target is None:
            if not open_ended:
                problems.append(f"sends {prefix}{key}")
        elif inner is not None and target.type in structs:
            problems += diff_request(inner, structs[target.type], structs, f"{prefix}{key}.")
        elif inner is not None or target.type in structs:
            problems.append(f"nesting of {prefix}{key}")
    for f in fields:
        if f.required and not f.flatten and not set(f.names) & set(sent):
            problems.append(f"omits {prefix}{f.names[0]}")
    return problems


def mismatches(plugin, server):
    """Every way a plugin call misses the server, as `<route>: <problem>`."""
    routes, out = server_routes(server), set()
    for call in plugin_calls(plugin):
        route = routes.get(call.endpoint)
        if route is None:
            out.add(f"{call.endpoint}: no such POST route")
            continue
        problems = [] if route.request is None else diff_request(call.sends, route.request, route.structs)
        if call.array != route.array:
            problems.append("response is " + ("an array" if route.array else "an object"))
        # FJsonObject keys compare case-insensitively.
        answered, read = {k.lower() for k in route.response}, {k.lower() for k in call.reads}
        problems += [f"reads {k}" for k in call.reads if k.lower() not in answered]
        if "success" in answered and "success" not in read and not call.checks_envelope:
            problems.append("ignores success")
        out.update(f"{call.endpoint}: {p}" for p in problems)
    return out


if __name__ == "__main__":
    print("\n".join(sorted(mismatches(plugin_sources(), server_sources()))))
