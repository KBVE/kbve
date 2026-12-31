"""Steps three to five of the merged-play script."""

import json
import math
import time

from play_common import bag_of, count, me, nearest, note, player_record, seed, square
from rig import ITEMS, Bot, records, thing


def beasts(bot, at, reach=900):
    rows = [row for row in bot.near() if row["beast"] and row["at"] and row["hp"] and row["hp"][0] > 0]
    return sorted(
        (row for row in rows if math.dist(row["at"], at) < reach),
        key=lambda row: math.dist(row["at"], at),
    )


def hp(bot):
    return bot.state()["body"]["hp"]


def step3(ctx):
    step = "3 flask, draught, food"
    server, bot = ctx["server"], ctx["bot"]
    spot = [760.0, 40.0]
    found = bot.ask(f"path 760 40 760 40 16")
    bot = ctx["bot"] = seed(
        server, bot, at=spot, health=5,
        items=[thing("STEW", 2), thing("FIRE_FLASK", 4), thing("RAGE_DRAUGHT", 2)],
    )
    state = bot.state()
    at = state["body"]["at"]
    print("out at", at, state["body"]["hp"], state["body"]["rage"], flush=True)
    time.sleep(1)
    h0 = hp(bot)
    time.sleep(5)
    h1 = hp(bot)
    plain = (h1[0] - h0[0]) / 5
    print("plain mend per second", plain, flush=True)

    state = bot.state()
    eat = square(state, "STEW")
    before = hp(bot)
    bot.send("Sip", {"body": me(state), "square": eat})
    time.sleep(1.2)
    after = hp(bot)
    time.sleep(5)
    later = hp(bot)
    state = bot.state()
    fed = (later[0] - after[0]) / 5
    note(step, "stew heals and goes down", after[0] > before[0] and count(state, "STEW") == 1, (before, after, count(state, "STEW")))
    note(step, "stew mends on after", fed > plain + 0.5, ("plain/s", plain, "fed/s", fed, later))

    time.sleep(16)
    found = []
    for _ in range(40):
        at = bot.state()["body"]["at"]
        found = beasts(bot, at)
        if found:
            break
        time.sleep(1)
    print("beasts", [(row["beast"], row["at"], row["hp"]) for row in found[:4]], flush=True)
    if not found:
        note(step, "a creature to throw at", False, "none replicated within 900px")
    else:
        target = found[0]
        ok, where = bot.walk(*target["at"], within=70, secs=40)
        rows = beasts(bot, bot.state()["body"]["at"], reach=96)
        print("in reach", ok, where, [(row["e"], row["hp"], row["at"]) for row in rows], flush=True)
        state = bot.state()
        flask = square(state, "FIRE_FLASK")
        had = {row["e"]: row["hp"][0] for row in beasts(bot, state["body"]["at"], reach=400)}
        flasks = count(state, "FIRE_FLASK")
        bot.send("Sip", {"body": me(state), "square": flask})
        time.sleep(1.5)
        now = {row["e"]: row["hp"][0] for row in beasts(bot, state["body"]["at"], reach=400)}
        burnt = {key: (had[key], now.get(key)) for key in had if now.get(key, -1) != had[key]}
        state = bot.state()
        note(step, "a flask is spent and burns what is near", count(state, "FIRE_FLASK") == flasks - 1 and bool(burnt), (count(state, "FIRE_FLASK"), burnt))

    time.sleep(4)
    state = bot.state()
    far = [state["body"]["at"][0], state["body"]["at"][1]]
    rage0 = state["body"]["rage"]
    draught = square(state, "RAGE_DRAUGHT")
    bot.send("Sip", {"body": me(state), "square": draught})
    time.sleep(1.5)
    state = bot.state()
    if rage0[0] >= rage0[1]:
        note(step, "a rage draught fills rage (not measured: the fight filled it first)", count(state, "RAGE_DRAUGHT") == 1, (rage0, state["body"]["rage"]))
    else:
        note(step, "a rage draught fills rage", state["body"]["rage"][0] > rage0[0] and count(state, "RAGE_DRAUGHT") == 1, (rage0, state["body"]["rage"], count(state, "RAGE_DRAUGHT")))

    state = bot.state()
    flask = square(state, "FIRE_FLASK")
    before_flasks = count(state, "FIRE_FLASK")
    bot.send("Sip", {"body": me(state), "square": flask})
    time.sleep(1.5)
    state = bot.state()
    note(step, "a sip inside the draught's wait is refused and the flask kept", count(state, "FIRE_FLASK") == before_flasks, (before_flasks, count(state, "FIRE_FLASK")))
    note(step, "server alive", server.alive(), "")


def chase_ends(bot, secs=40):
    """Stands still until the watch says it caught the thief or lost them, or
    `secs` pass with neither: what a cry came to."""
    end = time.time() + secs
    heard = []
    while time.time() < end:
        for row in bot.near():
            said = row["saying"] or ""
            if ("Got you" in said or "Lost them" in said) and (row["name"], said) not in heard:
                heard.append((row["name"], said))
                return said, heard
        time.sleep(0.5)
    return None, heard


def scouts_near(bot, within=16 * 16):
    at = bot.state()["body"]["at"]
    return sorted(
        (round(math.dist(row["at"], at)), row["name"])
        for row in bot.near()
        if row["npc"] and row["at"] and math.dist(row["at"], at) < within
    )


def step4(ctx):
    step = "4 lock, chased, caught, refused"
    server, bot = ctx["server"], ctx["bot"]
    stalls = bot.ask("stalls")
    towns = {}
    print("stalls", len(stalls), "walkable", sum(row["walkable"] for row in stalls), "of which reopen sends home", sum(row["walkable"] and not row["reopens"] for row in stalls), flush=True)
    ctx["stall_rows"] = stalls
    for stall in (row for row in stalls if row["reopens"] and row["walkable"]):
        towns.setdefault(stall["town"], []).append(stall)
    print({town: len(rows) for town, rows in towns.items()}, flush=True)
    if not towns:
        note(step, "a stall a save can reopen at", False, "every walkable stall front reads as unwalkable to saving::reopen")
        return
    town, rows = max(towns.items(), key=lambda pair: len(pair[1]))
    if len(rows) < 2:
        rows = rows + [row for row in stalls if row["town"] == town and row not in rows]
    rows = sorted(rows, key=lambda row: row["mechanism"] != "Tumbler")
    first, second = rows[0], rows[1]
    print("stalls", first, second, flush=True)
    bot = ctx["bot"] = seed(
        server, bot, at=first["front"], purse=5000, health=450,
        items=[thing("IRON_LOCKPICK", 3)],
        xp={"thievery": 5_000_000},
        clock=30 * 1440 + 0.45 * 1440,
    )
    state = bot.state()
    print("at stall", state["body"]["at"], state["purse"], state["clock"], flush=True)
    note(step, "seeded at a stall", math.dist(state["body"]["at"], first["front"]) < 12, (state["body"]["at"], first["front"], state["purse"]))
    keepers = [row for row in bot.near() if row["npc"] and row["at"] and math.dist(row["at"], state["body"]["at"]) < 200]
    print("near", [(row["name"], row["at"]) for row in keepers][:8], flush=True)

    store = {"Shop": first["house"]}
    mark = bot.mark()
    bot.send("Look", {"store": store, "open": True})
    time.sleep(1)
    print("laden", json.dumps(bot.msgs(mark, "Laden"))[:400], flush=True)

    lock = {"Shop": first["house"]}
    level = 60
    solved = bot.ask("lock " + json.dumps({"lock": lock, "pick": "iron-lockpick", "level": level}))
    print("lock", solved, flush=True)
    if solved.get("mechanism") != "Tumbler":
        note(step, "a tumbler lock to work", False, solved)
    mark = bot.mark()
    bot.send("PickLock", {"lock": lock, "worked": {"Pressed": solved["presses"]}})
    time.sleep(1.5)
    told = bot.msgs(mark, "Thieved")
    note(step, "a shop's lock is picked", "Opened" in json.dumps(told), told)
    named = [row for row in bot.near() if row["saying"]]
    print("saying", [(row["name"], row["saying"]) for row in named], flush=True)
    till = coins_paid(bot.msgs(mark, "Gathered"))
    robbed = 5000 + till
    note(step, "a picked till pays", till > 0, (till, [(row["name"], row["saying"]) for row in named]))
    print("bodies within 16 tiles", scouts_near(bot)[:12], flush=True)
    said, heard = chase_ends(bot)
    state = bot.state()
    print("chase", said, heard, state["purse"], flush=True)
    note(step, "the watch runs the thief down", said is not None and "Got you" in said, (said, heard))
    note(step, "a caught thief gives the till back", state["purse"] == 5000, ("robbed to", robbed, "after", state["purse"]))

    bot.walk(*second["front"], within=10, secs=60)
    state = bot.state()
    print("second stall", state["body"]["at"], flush=True)
    mark = bot.mark()
    bot.send("Stow", {"from": {"Shop": second["house"]}, "to": {"Body": me(state)}, "square": 0, "count": 1, "into": None})
    time.sleep(1.5)
    shown = [(row["name"], row["saying"]) for row in bot.near() if row["saying"]]
    state2 = bot.state()
    note(step, "a caught thief is refused at the next stall", any("thief" in (say or "").lower() for _, say in shown) and state2["purse"] == state["purse"] and count(state2, "APPLE") == count(state, "APPLE"), (shown, state2["purse"]))

    note(step, "server alive", server.alive(), "")


def coins_paid(paid):
    return sum(count for row in paid for key, count in row.get("items", []) if key == ITEMS["COIN"])


def step4c(ctx):
    step = "4c lock, ran, got away"
    server, bot = ctx["server"], ctx["bot"]
    stalls = [row for row in bot.ask("stalls") if row["reopens"] and row["walkable"]]
    stalls = sorted(stalls, key=lambda row: row["mechanism"] != "Tumbler")
    tried = []
    for stall in stalls[::max(1, len(stalls) // 6)][:6]:
        bot = ctx["bot"] = seed(
            server, bot, at=stall["front"], purse=5000, health=450,
            items=[thing("IRON_LOCKPICK", 3)],
            xp={"thievery": 5_000_000},
            clock=30 * 1440 + 0.45 * 1440,
        )
        time.sleep(2)
        near = [row for row in scouts_near(bot, within=6 * 16) if "Scout" in row[1] or "Watch" in row[1]]
        tried.append((stall["town"], near[:3]))
        if not near:
            break
    print("stalls tried", tried, flush=True)
    note(step, "a stall with no watch at its elbow", not near, tried)
    lock = {"Shop": stall["house"]}
    solved = bot.ask("lock " + json.dumps({"lock": lock, "pick": "iron-lockpick", "level": 60}))
    mark = bot.mark()
    bot.send("PickLock", {"lock": lock, "worked": {"Pressed": solved["presses"]}})
    time.sleep(0.4)
    at = bot.state()["body"]["at"]
    away = [at[0] + 40 * 16, at[1]]
    bot.line(f"goto {away[0]} {away[1]} 24 25 1")
    time.sleep(0.4)
    told = bot.msgs(mark, "Thieved")
    robbed = 5000 + coins_paid(bot.msgs(mark, "Gathered"))
    cried = [(row["name"], row["saying"]) for row in bot.near() if row["saying"]]
    note(step, "picked in sight", "Opened" in json.dumps(told) and any("thief" in (say or "") for _, say in cried), (told, cried))
    bot.await_event(("arrived", "stuck"), 30)
    now_at = bot.state()["body"]["at"]
    print("ran", round(math.dist(now_at, at) / 16, 1), "tiles", flush=True)
    said, heard = chase_ends(bot, secs=35)
    state = bot.state()
    print("chase", said, heard, state["purse"], flush=True)
    note(step, "a thief who ran is not caught", said is None or "Lost them" in said, (said, heard))
    note(step, "and keeps the till", state["purse"] == robbed and robbed > 5000, ("robbed to", robbed, "after", state["purse"]))
    note(step, "server alive", server.alive(), "")


def stepL(ctx):
    """The dock tower's lift, ridden: in at car 0's mouth when it is down, up,
    leaning on every rail but the deck's at the top, off onto the deck, the
    party after, and back down."""
    step = "L lift ride, rail, deck, party, down"
    server, bot = ctx["server"], ctx["bot"]
    tile = 16
    tower = bot.ask("lift 0")[0]
    car = tower["cars"][0]
    deck = tower["deck"]
    keys = bot.ask("keys")
    start = [car["mouth"][0], car["mouth"][1] - 3 * tile]
    bot = ctx["bot"] = seed(server, bot, at=start, health=450)
    time.sleep(4)

    def now_car():
        state = bot.state()
        return bot.ask(f"lift {state['now'] or state['clock']}")[0]["cars"][0]

    def wait(test, secs):
        end = time.time() + secs
        while time.time() < end:
            held = now_car()
            if test(held):
                return held
            time.sleep(0.25)
        return None

    # A whole wait at the mouth, not the tail of one.
    wait(lambda held: not held["ground_open"], 30)
    wait(lambda held: held["ground_open"], 30)
    bot.goto(*car["car"], within=3, secs=6)
    at = bot.state()["body"]["at"]
    note(step, "boards car 0 at its mouth", math.dist(at, car["car"]) < 20, (at, car["car"]))
    up = wait(lambda held: held["state"] == "Up", 30)
    time.sleep(0.4)
    off = [deck[0] - car["car"][0], deck[1] - car["car"][1]]
    for name, way in keys.items():
        if way[0] * off[0] + way[1] * off[1] > 0.0:
            continue
        bot.line(f"press {name} run")
        # The bot walks no prediction of its own: its body is where the
        # server last said, which trails a press by a few updates.
        time.sleep(1.6)
        seen = []
        for _ in range(4):
            body = bot.state()["body"]
            seen.append((body["at"], body["velocity"], body["storey"]))
            time.sleep(0.1)
        bot.line("stop")
        still = all(math.dist(there, seen[0][0]) < 0.6 for there, _, _ in seen)
        resting = all(abs(v[0]) < 1.0 and abs(v[1]) < 1.0 for _, v, _ in seen)
        note(step, f"leaning {name} on a rail at the top stands at rest", up is not None and still and resting, seen)
    bot.goto(*deck, within=12, secs=8)
    body = bot.state()["body"]
    note(step, "steps off onto the deck", body["storey"] == 4, (body["at"], body["storey"]))

    end = time.time() + 50
    party = []
    while time.time() < end:
        party = bot.state()["party"]
        if party and all(row["storey"] == 4 and math.dist(row["at"], deck) < 6 * tile for row in party):
            break
        time.sleep(1)
    note(step, "the party comes up by the lift", bool(party) and all(row["storey"] == 4 for row in party), [(row["name"], row["at"], row["storey"]) for row in party])

    opened = wait(lambda held: held["top_open"], 40)
    print("at the top gate", opened, bot.state()["now"], flush=True)
    ok, where = bot.goto(*car["car"], within=3, secs=6)
    print("into the car from the deck", ok, where, now_car(), flush=True)
    wait(lambda held: held["state"] == "Down", 30)
    time.sleep(0.4)
    bot.goto(*start, within=12, secs=8)
    body = bot.state()["body"]
    note(step, "rides back down and out by the mouth", body["storey"] == 0 and math.dist(body["at"], start) < 2 * tile, (body["at"], body["storey"]))
    note(step, "server alive", server.alive(), "")


def lift_until_felt(bot, tries=400):
    """Goes after whoever walks near until a hand is felt, which is a natural
    one on the d20 whatever the level: one go in twenty that lands in reach."""
    for go in range(tries):
        state = bot.state()
        at = state["body"]["at"]
        people = []
        for row in bot.near():
            if row["npc"] and row["at"] and row["name"] in ("Forager", "Porter", "Travelling merchant", "Stallholder", "Fishmonger"):
                place = row["at"]
                if row.get("gait"):
                    vx, vy, since = row["gait"]
                    lapsed = max(state["clock"] - since, 0)
                    place = [place[0] + vx * lapsed, place[1] + vy * lapsed]
                people.append({**row, "at": place})
        if not people:
            time.sleep(1)
            continue
        people.sort(key=lambda row: math.dist(row["at"], at))
        target = people[0]
        if math.dist(target["at"], at) > 22:
            bot.goto(*target["at"], within=10, secs=4, run=True)
        mark = bot.mark()
        bot.send("LiftPurse", {"at": target["at"]})
        time.sleep(1.2)
        told = json.dumps(bot.msgs(mark, "Thieved"))
        if "OutOfReach" not in told:
            print("lift", go, target["name"], told[:160], bot.state()["purse"], flush=True)
        if "Noticed" in told:
            return told
        if "OutOfReach" not in told:
            time.sleep(2.5)
    return None


def step4b(ctx):
    step = "4b felt, fined, refused"
    server, bot = ctx["server"], ctx["bot"]
    every = bot.ask("stalls")
    lost = next(row for row in every if row["walkable"] and not row["reopens"])
    bot = ctx["bot"] = seed(server, bot, at=lost["front"], health=450)
    state = bot.state()
    note("reopen", "a body comes back where a save holds it", math.dist(state["body"]["at"], lost["front"]) < 12, ("saved", lost["front"], "stands", state["body"]["at"]))
    stalls = [row for row in every if row["reopens"] and row["walkable"]]
    towns = {}
    for stall in stalls:
        towns.setdefault(stall["town"], []).append(stall)
    rows = max(towns.values(), key=len)
    bot = ctx["bot"] = seed(
        server, bot, at=rows[0]["front"], purse=5000, health=450,
        xp={"thievery": 0}, clock=30 * 1440 + 0.45 * 1440,
    )
    state = bot.state()
    print("raw thief at", state["body"]["at"], state["purse"], flush=True)
    felt = lift_until_felt(bot)
    time.sleep(1)
    shown = [(row["name"], row["saying"]) for row in bot.near() if row["saying"]]
    print("bodies within 16 tiles", scouts_near(bot)[:12], flush=True)
    said, heard = chase_ends(bot)
    state = bot.state()
    caught = said is not None and "Got you" in said
    note(step, "a felt hand is chased", felt is not None and said is not None, (felt, said, heard, shown))
    note(step, "fined only when caught", (state["purse"] < 5000) == caught, (said, state["purse"]))
    held = state["purse"]
    stall = min(rows, key=lambda row: math.dist(row["front"], state["body"]["at"]))
    ok, where = bot.walk(*stall["front"], within=10, secs=60)
    print("to a stall", ok, where, flush=True)
    bot.send("Stow", {"from": {"Shop": stall["house"]}, "to": {"Body": me(state)}, "square": 0, "count": 1, "into": None})
    time.sleep(1.5)
    shown = [(row["name"], row["saying"]) for row in bot.near() if row["saying"]]
    after = bot.state()
    note(step, "and refused at a stall", any("thief" in (say or "").lower() for _, say in shown) and after["purse"] == held, (ok, shown, after["purse"]))
    time.sleep(6.5)
    tills = records("tills")
    print("treasury", json.dumps(tills)[:400], flush=True)
    note(step, "server alive", server.alive(), "")


def step5(ctx):
    step = "5 party, cart, field, kill -9, disband"
    server, bot = ctx["server"], ctx["bot"]
    fields = bot.ask("sow")
    carts = bot.ask("carts")
    print("fields", fields[:3], len(fields), flush=True)
    if not fields:
        note(step, "a field to sow", False, "ask sow found none")
        return
    field = fields[0]
    tile = 16
    middle = [(field["low"][0] + 0.5) * tile, (field["low"][1] + 0.5) * tile]
    state = bot.state()
    print("cart near", [cart for cart in carts][:4], flush=True)

    def hoed(kit):
        for garb in kit:
            if garb["slot"] == "Pick":
                garb["pick"] = hoe
        return kit

    hoe = bot.ask("hoe")
    seed_stack = {"item": {"Thing": field["seed"]}, "count": 12}
    # Three years on keeps the crop's turn and is past anything step 4 settled.
    opens = math.floor(field["elapsed"] / 1440) * 1440 + 36 * 1440
    bot = ctx["bot"] = seed(
        server, bot, at=[85.8, 157.3], items=[seed_stack], clock=opens - 50, wear=hoed,
    )
    ok, where = bot.walk(*middle, within=14)
    state = bot.state()
    print("walked to the field", ok, where, state["clock"], "opens", opens, flush=True)
    while bot.state()["clock"] < opens + 1:
        time.sleep(0.5)
    state = bot.state()
    if math.dist(state["body"]["at"], middle) > 40:
        # Whatever roams out here can kill a body before the season opens.
        print("fell before sowing; walking back", state["body"]["at"], flush=True)
        ok, where = bot.walk(*middle, within=14)
        state = bot.state()
    print("at field", state["body"]["at"], state["clock"], [g for g in state["body"]["wearing"]["kit"] if g["slot"] == "Pick"], flush=True)
    seeds = sum(s["count"] for s in bag_of(state) if s and s["item"].get("Thing") == field["seed"])
    bot.goto(*middle, within=10, secs=10)
    mark = bot.mark()
    for nth in range(6):
        spot = [middle[0], middle[1] + (nth % 3) * tile]
        bot.send("DeedRequest", {"deed": "Till", "at": spot})
        time.sleep(0.7)
    time.sleep(1)
    state = bot.state()
    left = sum(s["count"] for s in bag_of(state) if s and s["item"].get("Thing") == field["seed"])
    rows = bot.rows()
    print("sown rows", rows["sown"][:6], flush=True)
    mine = [row for row in rows["sown"] if row["field"] == field["low"]]
    note(step, "a tile is sown from the bag", left < seeds and bool(mine), (seeds, left, mine, bot.msgs(mark, "Gathered")))

    at = state["body"]["at"]
    cart = min(carts, key=lambda row: math.dist(row["at"], at))
    print("nearest cart", cart, flush=True)
    ok, where = bot.walk(*cart["at"], within=28, secs=100)
    mark = bot.mark()
    bot.send("Hitch", {"cart": cart["cart"], "on": True})
    time.sleep(1)
    rows = bot.rows()
    held = [row for row in rows["carts"] if row["cart"] == cart["cart"]]
    note(step, "a cart is taken up", bool(held) and held[0]["held_by"] == state["id"], (ok, where, held))
    pulled = None
    if held:
        away = [cart["at"][0] + 60, cart["at"][1]]
        for way in ([60, 0], [-60, 0], [0, 60], [0, -60]):
            target = [cart["at"][0] + way[0], cart["at"][1] + way[1]]
            ok, where = bot.goto(*target, within=8, secs=5)
            if ok:
                break
        time.sleep(0.5)
        bot.send("Hitch", {"cart": cart["cart"], "on": False})
        time.sleep(1)
        rows = bot.rows()
        pulled = [row for row in rows["carts"] if row["cart"] == cart["cart"]]
        moved = pulled and math.dist(pulled[0]["at"], cart["at"]) > 8 and pulled[0]["held_by"] is None
        note(step, "a cart is parked elsewhere", bool(moved), pulled)

    state = bot.state()
    party = {row["slot"]: row for row in state["party"]}
    note(step, "a party walks with the player", len(party) == 2, {slot: row["name"] for slot, row in party.items()})
    time.sleep(6.5)
    saved = records("companion")
    saved_carts = records("cart")
    saved_sown = records("sown")
    print("saved", [row[0] for row in saved], saved_carts, [row for row in saved_sown if str(field["low"][0]) in row[0]], flush=True)

    bot.quit()
    server.kill9()
    t0 = time.time()
    server.start()
    print("reopened after kill -9 in", round(time.time() - t0, 1), flush=True)
    print(server.text()[-900:], flush=True)
    bot = ctx["bot"] = Bot()
    bot.joined()
    bot.settled()
    time.sleep(4)
    after = bot.state()
    returned = {row["slot"]: row for row in after["party"]}
    note(step, "companions return after kill -9", set(returned) == set(party), {slot: (row["name"], row["hp"]) for slot, row in returned.items()})
    rows = bot.rows()
    print("after rows", rows["carts"], rows["sown"][:4], flush=True)
    still = [row for row in rows["carts"] if row["cart"] == cart["cart"]]
    if pulled:
        note(step, "the cart returns where it was parked", bool(still) and math.dist(still[0]["at"], pulled[0]["at"]) < 2, (pulled, still))
    sown_after = [row for row in rows["sown"] if row["field"] == field["low"]]
    note(step, "the field returns sown", bool(sown_after) and sown_after[0]["tiles"] >= mine[0]["tiles"], (mine, sown_after))
    note(step, "the seed count held", sum(s["count"] for s in bag_of(after) if s and s["item"].get("Thing") == field["seed"]) == left, left)

    # disband: the owner leaves, the keep runs out, the party goes with real replicated bodies.
    watcher = Bot(name="watcher", secret="cd" * 32)
    watcher.joined()
    watcher.settled()
    bot.quit()
    t0 = time.time()
    while time.time() - t0 < 140 and server.alive():
        if "did not come back" in server.text():
            break
        time.sleep(1)
    time.sleep(5)
    note(step, "disband after the keep runs out does not panic", server.alive(), server.text()[-500:])
    own = watcher.state()["party"]
    gone = [row for row in watcher.near() if row["name"] in {r["name"] for r in party.values()}]
    note(step, "the party is gone from the world", len(gone) <= len(own), ("seen", len(gone), "watcher's own", len(own), server.text().count("did not come back")))
    watcher.quit()
    bot = ctx["bot"] = Bot()
    bot.joined()
    bot.settled()
    time.sleep(4)
    again = bot.state()
    note(step, "they come back with the player", {row["slot"] for row in again["party"]} == set(party), [row["name"] for row in again["party"]])
