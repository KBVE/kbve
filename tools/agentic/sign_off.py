"""The owner's yes to pull requests held for them: shows what changed, takes hold::owner off and records the head.

Usage: moon run agentic:sign-off [-- <number>...]; without a number it lists what waits.
Meant for the owner's own terminal, as the account gh is signed in with. It turns away a session that says it is one, which is no proof of who signs.
"""

import os
import subprocess
import sys
from urllib.parse import quote

import harness

LABEL = harness.HOLD_LABEL


def owner_token():
    """The token gh is signed in with: the owner's, in the owner's own terminal."""
    r = subprocess.run(
        ["gh", "auth", "token"], check=False, capture_output=True, text=True
    )
    if r.returncode or not r.stdout.strip():
        sys.exit("sign-off acts as the account gh is signed in with: run `gh auth login`")
    return r.stdout.strip()


def pull(number, token):
    return harness.pr_info(harness.github("GET", f"pulls/{number}", token))


def refusal(env, tty):
    """Why this is not the owner at their terminal, or None."""
    if any(k in env for k in ("KBVE_AGENT_ROLE", "CLAUDECODE")):
        return "only the owner signs off: run it in a terminal of your own, not in an agent's session"
    if not tty:
        return "only the owner signs off: this needs a terminal to ask in"
    return None


def plain(text):
    """Text that cannot steer the terminal: what does not print is shown as its escape."""
    return "".join(
        c if c in "\n\t" or c.isprintable() else ascii(c)[1:-1] for c in text
    )


def line(text):
    return plain(text).replace("\n", "\\n").replace("\t", "\\t")


def show(base, head, top, *args):
    r = subprocess.run(
        ["git", "diff-tree", "-r", "--no-renames", "--no-color", *args, base, head]
        + (["--", "*.proto"] if "-p" in args else []),
        cwd=top,
        check=False,
        capture_output=True,
    )
    if r.returncode:
        sys.exit(f"git diff-tree: {r.stderr.decode(errors='replace').strip()}")
    print(plain(r.stdout.decode(errors="backslashreplace")))


def signed_before(number, token):
    return bool(harness.sign_offs(harness.pr_comments(number, token)))


def note(sha, changes, held):
    text = f"Signed off at {sha} with `agentic:sign-off`, from the GitHub account that posted this."
    if held:
        text += f" {LABEL} is taken off."
    text += (
        " It covers this head only: `merge` refuses any other. It does not prove that the owner"
        " gave it, as a session that uses their account can post the same."
    )
    if changes:
        text += "\n\nProtos shown, blob before and after:\n\n"
        text += "\n".join(
            f"- `{line(path).replace('`', chr(39))}` {old} {new}"
            for path, old, new in changes
        )
    text = harness.disarm(harness.defuse(text))
    return f"{text}\n\n{harness.sign_off_marker(sha, harness.proto_digest(changes))}"


def sign_off(number, ask=input):
    token = owner_token()
    pr = pull(number, token)
    if pr["state"] != "open":
        print(f"#{number} is {pr['state']}")
        return False
    held = LABEL in pr["labels"]
    if not held and not signed_before(number, token):
        print(f"#{number} is not held: nothing to sign off")
        return False
    top = harness.root()
    base, head = harness.fetch_pr(pr, top)
    changes = harness.proto_changes(base, head, top)
    gate = harness.gate_state(head, token)["status"] or "missing"
    print(f"\n#{number} {line(pr['title'])}\n{pr['url']}")
    labels = line(", ".join(pr["labels"])) or "none"
    print(f"head {head[:10]}, {harness.GATE} {gate}, labels: {labels}\n")
    show(base, head, top, "--stat=160")
    if changes:
        show(base, head, top, "-p", "--text")
    print(f"{len(changes)} protos changed, shown above" if changes else "no proto changed")
    if ask(f"Type {number} to sign it off, or Enter to leave it: ").strip().lstrip(
        "#!"
    ) != str(number):
        print("left as it is")
        return False
    if pull(number, token)["head_sha"] != head:
        print("it changed while you read it: run this again")
        return False
    harness.post_comment(number, token, note(head, changes, held))
    if held:
        harness.github("DELETE", f"issues/{number}/labels/{quote(LABEL, safe='')}", token)
    print(f"#{number} is signed off at {head[:10]}")
    return True


def main(argv):
    numbers = [a.lstrip("#!") for a in argv]
    if not all(n.isdecimal() for n in numbers):
        sys.exit(__doc__)
    if not numbers:
        # The issues listing holds pull requests too; they are the ones with a pull_request key.
        found = harness.github_pages("issues", owner_token(), state="open", labels=LABEL)
        held = [i for i in found if "pull_request" in i]
        for pr in held:
            print(f"#{pr['number']} {line(pr['title'])}")
        return print(
            "nothing waits for you"
            if not held
            else "sign off: moon run agentic:sign-off -- <number>"
        )
    why = refusal(os.environ, sys.stdin.isatty())
    if why:
        sys.exit(why)
    for n in numbers:
        sign_off(n)


if __name__ == "__main__":
    main(sys.argv[1:])
