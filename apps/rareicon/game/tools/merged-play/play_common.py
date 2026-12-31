"""What every step of the merged-play script leans on."""

import json
import math
import time

from rig import ITEMS, SAVE, Bot, Server, records, rewrite, thing

NAMES = {value: key for key, value in ITEMS.items()}
RESULTS = []


def note(step, what, ok, evidence=""):
    line = f"[{step}] {'PASS' if ok else 'FAIL'} {what}: {evidence}"
    print(line, flush=True)
    RESULTS.append((step, what, ok, str(evidence)))
    return ok


def bag_of(state, who="Player"):
    for bag in state["bags"]:
        if who in bag["body"]:
            return bag["slots"]
    return []


def count(state, name):
    return sum(
        stack["count"]
        for stack in bag_of(state)
        if stack and stack["item"].get("Thing") == ITEMS[name]
    )


def square(state, name):
    for nth, stack in enumerate(bag_of(state)):
        if stack and stack["item"].get("Thing") == ITEMS[name]:
            return nth
    return None


def me(state):
    return {"Player": state["id"]}


def player_record():
    (key, version, body), *_ = records("player")
    return key, version, body


def seed(server, bot, at=None, items=(), xp=None, purse=None, health=None, wear=None, env=None, mana=None, clock=None):
    """Stops the world, writes what the step needs into the save, opens it."""
    state = bot.state()
    bot.quit()
    time.sleep(6)
    server.stop()
    key, version, body = player_record()
    if at:
        body["position"] = list(at)
    bag = body["bag"]
    for stack in items:
        free = bag.index(None)
        bag[free] = {**stack, "worn": {"milli": 0, "since": 0}}
    if purse is not None:
        body["purse"] = purse
    if health is not None:
        body["health"] = health
    if mana is not None:
        body["mana"] = mana
    if wear:
        body["wearing"]["kit"] = wear(body["wearing"]["kit"])
    rewrite("player", key, version, body)
    if clock is not None:
        (time_key, time_version, held), *_ = records("clock")
        moved = {**held, "elapsed": clock} if isinstance(held, dict) else clock
        rewrite("clock", time_key, time_version, moved)
    if xp:
        player = str(state["id"])
        held = {row[0]: row for row in records("skills")}
        now = held[player][2] if player in held else {}
        rewrite("skills", player, 1, {**now, **xp})
    if env:
        server.env.update(env)
    server.start()
    fresh = Bot()
    fresh.joined()
    fresh.settled()
    time.sleep(2.5)
    return fresh


def nearest(rows, at, test):
    picked = [row for row in rows if test(row)]
    return min(picked, key=lambda row: math.dist(row["at"], at), default=None)


def work(bot, deed, at, blows=30):
    """Blows at a swing's pace, a claim after each, until the server pays."""
    mark = bot.mark()
    for _ in range(blows):
        bot.send("DeedRequest", {"deed": deed, "at": at})
        time.sleep(0.55)
        bot.send("Took", {"deed": deed, "at": at})
        time.sleep(0.15)
        # A companion's own work is told over the same message, from elsewhere.
        paid = [row for row in bot.msgs(mark, "Gathered") if math.dist(row["at"], at) < 8]
        if paid:
            return paid
    return []


def at_station(bot, action, station):
    """Walks to the nearest of `station` that a body really reaches `action` from."""
    at = bot.state()["body"]["at"]
    pieces = sorted(bot.ask(f"stations {station}"), key=lambda row: math.dist(row["at"], at))
    for piece in pieces[:6]:
        for ring in (10, 16, 22):
            for turn in range(8):
                x = piece["at"][0] + ring * math.cos(turn * math.pi / 4)
                y = piece["at"][1] + ring * math.sin(turn * math.pi / 4)
                found = bot.ask(f"reach {action} {x} {y} {piece['storey']}")
                if not (found["reached"] and found["walkable"]):
                    continue
                now = bot.state()["body"]["at"]
                if not bot.ask(f"path {now[0]} {now[1]} {x} {y} 14"):
                    continue
                bot.walk(x, y, within=4, secs=60)
                now = bot.state()["body"]["at"]
                if bot.ask(f"reach {action} {now[0]} {now[1]} {piece['storey']}")["reached"]:
                    return True, now
    return False, bot.state()["body"]["at"]


def beside(bot, action, piece, storey=0, routed=False):
    """A spot on `storey` that reaches `action`'s station by `piece`, and with
    `routed` one this body can walk to."""
    at = bot.state()["body"]["at"]
    for ring in (8, 16, 24, 32):
        for turn in range(16):
            x = piece[0] + ring * math.cos(turn * math.pi / 8)
            y = piece[1] + ring * math.sin(turn * math.pi / 8)
            found = bot.ask(f"reach {action} {x} {y} {storey}")
            if found["reached"] and found["walkable"]:
                if not routed or bot.ask(f"path {at[0]} {at[1]} {x} {y} 12"):
                    return [x, y]
    return None
