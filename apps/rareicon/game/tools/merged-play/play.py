"""The merged build, played: each merged-play check as a
function that checks state and says what it saw. `play.py 1 2 3 4 4b 5` runs
those steps in order on one world, and `0` just joins one; a step seeds the save for what it would otherwise
grind for, and everything after the seed goes through the real server."""

import json
import math
import sys
import time
import traceback

from later import step3, step4, step4b, step4c, step5, stepL
from play_common import RESULTS, at_station, beside, count, nearest, note, player_record, seed, thing, work
from rig import Bot, Server


def step0(ctx):
    ctx["server"] = Server(fresh=True)
    bot = ctx["bot"] = Bot()
    bot.joined()
    bot.settled()
    time.sleep(7)


def step1(ctx):
    step = "1 gather, craft, gate"
    server = ctx["server"] = Server(fresh=True)
    bot = ctx["bot"] = Bot()
    joined = bot.joined()
    state = bot.settled()
    time.sleep(3)
    state = bot.state()
    note(step, "join", state["body"]["hp"] is not None, joined)
    at = state["body"]["at"]
    kit = [garb["slot"] for garb in state["body"]["wearing"]["kit"]]
    print("kit", kit, flush=True)
    props = bot.ask(f"props {at[0]} {at[1]} 60")

    flower = nearest(props, at, lambda row: row.get("item") == "daisy")
    ok, where = bot.walk(*flower["at"], within=16)
    mark = bot.mark()
    bot.send("DeedRequest", {"deed": "Harvest", "at": flower["at"]})
    bot.send("Took", {"deed": "Harvest", "at": flower["at"]})
    time.sleep(1.5)
    paid = bot.msgs(mark, "Gathered")
    state = bot.state()
    note(step, "pick a daisy", bool(paid) and count(state, "DAISY") >= 1, (ok, paid, count(state, "DAISY")))

    moss = nearest(props, state["body"]["at"], lambda row: row.get("node") == "mossy-rock")
    ok, where = bot.walk(*moss["at"], within=14)
    paid = work(bot, "Mine", moss["at"])
    state = bot.state()
    note(step, "break a mossy rock", bool(paid) and count(state, "MOSSY_STONE") >= 1, (ok, where, paid, count(state, "MOSSY_STONE")))

    ok, where = at_station(bot, "scrape-moss", "grindstone")
    recipe = bot.ask("recipe scrape-moss")
    mark = bot.mark()
    bot.send("Craft", {"action": recipe["key"]})
    time.sleep(recipe["secs"] + 2)
    state = bot.state()
    crafted = bot.msgs(mark, "Crafted")
    note(step, "scrape moss at a grindstone", any("Ok" in row[0] if isinstance(row, list) else "Ok" in row for row in crafted), (ok, where, crafted, bot.msgs(mark, "Gathered")))

    iron = nearest(props, state["body"]["at"], lambda row: row.get("node") == "iron-vein")
    ok, where = bot.walk(*iron["at"], within=14)
    before = server.text().count("not levelled")
    paid = work(bot, "Mine", iron["at"], blows=4)
    gated = server.text().count("not levelled") - before
    note(step, "an iron vein refuses a new miner", not paid and gated > 0, (ok, where, "paid", paid, "refusals", gated))

    elm = nearest(props, state["body"]["at"], lambda row: row.get("node") == "elm-tree")
    ok, where = bot.walk(*elm["at"], within=30)
    before = server.text().count("not levelled")
    paid = work(bot, "Chop", elm["at"], blows=3)
    gated = server.text().count("not levelled") - before
    note(step, "an elm refuses a new feller", not paid and gated > 0, (ok, where, "paid", paid, "refusals", gated))

    state = bot.state()
    ok, where = at_station(bot, "simmer-stew", "hearth")
    recipe = bot.ask("recipe simmer-stew")
    mark = bot.mark()
    bot.send("Craft", {"action": recipe["key"]})
    time.sleep(2)
    crafted = bot.msgs(mark, "Crafted")
    note(step, "a stew refuses a new cook", "Level" in json.dumps(crafted), (ok, where, crafted))


def step2(ctx):
    step = "2 sigil"
    server, bot = ctx["server"], ctx["bot"]
    probe = bot.ask("stations lectern")
    piece = probe[0]
    spot = beside(bot, "bind-sigil-of-the-well", piece["at"], piece["storey"])
    print("lectern", piece, spot, flush=True)
    if spot is None:
        note(step, "a spot at a lectern", False, piece)
        return
    state = bot.state()
    hats = [garb for garb in state["body"]["wearing"]["kit"] if garb["slot"] == "Hat"]
    print("hats", hats, flush=True)

    def dressed(kit):
        if not any(garb["slot"] == "Hat" for garb in kit):
            kit.append({"slot": "Hat", "pick": 1, "hue": 0, "worn": {"milli": 0, "since": 0}, "mark": 0})
        if not any(garb["slot"] == "Jacket" for garb in kit):
            kit.append({"slot": "Jacket", "pick": 1, "hue": 0, "worn": {"milli": 0, "since": 0}, "mark": 0})
        return kit

    bot = ctx["bot"] = seed(
        server, bot, at=spot,
        items=[thing("SIGIL_OF_THE_WELL", 5), thing("SIGIL_OF_THE_WARD", 5)],
        xp={"enchanting": 5_000_000}, wear=dressed, mana=120,
    )
    state = bot.state()
    print("at lectern", state["body"]["at"], state["body"]["mana"], [g for g in state["body"]["wearing"]["kit"]], flush=True)
    note(step, "seeded body came back at the lectern", math.dist(state["body"]["at"], spot) < 8, state["body"]["at"])
    mana_before = state["body"]["mana"]
    for action, slot in (("bind-sigil-of-the-well", "Hat"), ("bind-sigil-of-the-ward", "Jacket")):
        recipe = bot.ask(f"recipe {action}")
        for go in range(5):
            mark = bot.mark()
            bot.send("Craft", {"action": recipe["key"]})
            samples = []
            for _ in range(int((recipe["secs"] + 1.5) * 4)):
                samples.append(bot.state()["body"]["mana"])
                time.sleep(0.25)
            print("mana through the bind", [row[0] for row in samples], samples[-1][1], flush=True)
            crafted = bot.msgs(mark, "Crafted")
            print(action, go, crafted, flush=True)
            state = bot.state()
            marks = {garb["slot"]: garb["mark"] for garb in state["body"]["wearing"]["kit"]}
            if marks.get(slot):
                break
        note(step, f"{action} takes", bool(marks.get(slot)), marks)
    state = bot.state()
    note(step, "mana top rises", state["body"]["mana"][1] > mana_before[1], (mana_before, state["body"]["mana"]))
    time.sleep(6.5)
    _, _, saved = player_record()
    marked = {garb["slot"]: garb["mark"] for garb in saved["wearing"]["kit"]}
    note(step, "the save holds the marks", marked.get("Hat") and marked.get("Jacket"), marked)
    top = state["body"]["mana"]

    bot.quit()
    time.sleep(1)
    server.kill9()
    t0 = time.time()
    server.start()
    print("reopened after kill -9 in", round(time.time() - t0, 1), flush=True)
    bot = ctx["bot"] = Bot()
    bot.joined()
    bot.settled()
    time.sleep(3)
    state = bot.state()
    marks = {garb["slot"]: garb["mark"] for garb in state["body"]["wearing"]["kit"]}
    note(step, "marks survive kill -9", marks.get("Hat") and marks.get("Jacket"), marks)
    note(step, "mana top after restart", state["body"]["mana"][1] == top[1], (top, state["body"]["mana"]))


STEPS = {"0": step0, "1": step1, "2": step2, "3": step3, "4": step4, "4b": step4b, "4c": step4c, "5": step5, "L": stepL}


def main():
    ctx = {}
    wanted = sys.argv[1:] or sorted(STEPS)
    try:
        for name in wanted:
            print(f"=== step {name}", flush=True)
            try:
                STEPS[name](ctx)
            except Exception:
                note(name, "step raised", False, traceback.format_exc()[-1200:])
                if not ctx["server"].alive():
                    print("SERVER DIED", ctx["server"].proc.returncode, ctx["server"].text()[-2500:], flush=True)
                    break
    finally:
        if "bot" in ctx:
            ctx["bot"].quit()
        if "server" in ctx and ctx["server"].alive():
            ctx["server"].stop()
    print(json.dumps(RESULTS, indent=0))


if __name__ == "__main__":
    main()
