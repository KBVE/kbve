"""The game's sizes, read from the Rust that holds them.

    python3 -m kit.sizing [path/to/sizing.rs]

Every `pub const NAME: f32 = <expr>;` in `rareicon_world::sizing` is read in
order and evaluated, an expression free to name a constant above it, so the kit
is rendered from the numbers the walk rule is built from and never from a copy.
"""

import ast
import operator
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", "..", ".."))
SIZING_RS = os.path.join(ROOT, "crates", "rareicon_world", "src", "sizing.rs")
HEIGHT_RS = os.path.join(ROOT, "crates", "rareicon_world", "src", "height.rs")

CONST = re.compile(r"^\s*pub const ([A-Z_][A-Z0-9_]*)\s*:\s*(f32|i32|u32)\s*=\s*(.+?);", re.M)
OPS = {
    ast.Add: operator.add,
    ast.Sub: operator.sub,
    ast.Mult: operator.mul,
    ast.Div: operator.truediv,
    ast.USub: operator.neg,
}


def evaluate(expr, known):
    def walk(node):
        if isinstance(node, ast.Expression):
            return walk(node.body)
        if isinstance(node, ast.Constant) and isinstance(node.value, (int, float)):
            return float(node.value)
        if isinstance(node, ast.Name):
            return known[node.id]
        if isinstance(node, ast.BinOp) and type(node.op) in OPS:
            return OPS[type(node.op)](walk(node.left), walk(node.right))
        if isinstance(node, ast.UnaryOp) and type(node.op) in OPS:
            return OPS[type(node.op)](walk(node.operand))
        raise ValueError(f"cannot evaluate {expr!r}")

    # Rust float literals (`1.`, `2.0_f32`) are Python's once the suffixes go.
    expr = re.sub(r"(?<=\d)_?[fiu]32\b", "", expr)
    return walk(ast.parse(expr, mode="eval"))


def read(path, names=None):
    known = {}
    with open(path) as f:
        for name, _, expr in CONST.findall(f.read()):
            known[name] = round(evaluate(expr, known), 6)
    return {k: v for k, v in known.items() if names is None or k in names}


def sizing(path=SIZING_RS):
    return read(path)


def level_rise(path=HEIGHT_RS):
    return read(path, {"LEVEL_RISE"})["LEVEL_RISE"]


if __name__ == "__main__":
    for k, v in sizing(*sys.argv[1:]).items():
        print(f"{k} = {v}")
    print("LEVEL_RISE =", level_rise())
