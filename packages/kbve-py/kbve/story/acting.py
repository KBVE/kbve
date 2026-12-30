"""A character acted rather than swapped: how a face gets from one expression
to the next, what it does while one is held, and how a line is mouthed.

Faces are sets of rig controls by name (MetaHuman's, as RigLogic takes them);
a posture is degrees each way the body bends. Nothing here draws: a timeline is
the controls and posture of each picture, for whatever draws them.
"""

FPS = 12
# How far along each picture of a change is, and past 1 how far it overshoots.
PACES = {
    "snap": [0.55, 1.14, 1.06],
    "ease": [0.18, 0.55, 0.88, 1.05],
    "slow": [0.1, 0.28, 0.52, 0.76, 0.93],
}
# How much sooner the eyes and brows get there than the mouth, and how much
# later the body does.
EYES_LEAD = 0.22
BODY_LAGS = 0.12
BLINK = [0.4, 1.0, 0.4]
# How far back to standing a body is in each picture after a clip.
SETTLE = [0.3, 0.6, 0.85]
BLINK_EVERY = 2.6
# The mouth shape for a letter, and how hard the head beats on it.
SHAPES = {
    **dict.fromkeys("aá", "talk_a"),
    **dict.fromkeys("eéiíy", "talk_e"),
    **dict.fromkeys("oó0", "talk_o"),
    **dict.fromkeys("uúw", "talk_u"),
    **dict.fromkeys("mbp", "talk_m"),
    **dict.fromkeys("fv", "talk_f"),
}
TALK_PUSH = 1.35


def upper(control):
    return control.startswith(("eye", "brow"))


def mixed(a, b, t):
    """Two sets of controls, `t` of the way from one to the other."""
    out = {}
    for c in set(a) | set(b):
        at = min(t + EYES_LEAD, 1.0) if upper(c) and t < 1.0 else min(t, 1.0)
        v = a.get(c, 0.0) * (1 - at) + b.get(c, 0.0) * at
        if v > 1e-3:
            out[c] = round(v, 4)
    return out


def leant(a, b, t):
    t = max(0.0, t - BODY_LAGS) if t < 1.0 else t
    return {k: round(a.get(k, 0.0) * (1 - t) + b.get(k, 0.0) * t, 3) for k in set(a) | set(b)}


def over(face, laid, share=1.0):
    """Controls laid over a face: whichever asks more of each."""
    out = dict(face)
    for c, v in laid.items():
        out[c] = round(min(1.0, max(out.get(c, 0.0), v * share)), 4)
    return out


# What a line is said through: a smile loosened to say one comes off the cheeks
# as well, which are not the mouth's.
CHEEKS = ("mouthCornerPull", "mouthDimple")


def loosened(face, share):
    return {c: v if upper(c) or c.startswith(CHEEKS) else round(v * share, 4) for c, v in face.items()}


def spoken(face, shape, presets, loud):
    if not shape:
        return face
    # A face already set is loosened first, or the shape is lost in it.
    return over(loosened(face, 0.65), presets[shape], TALK_PUSH * loud)


def blinked(face, shut):
    out = {c: v for c, v in face.items() if not c.startswith("eyeWiden")}
    return over(out, {"eyeBlinkL": shut, "eyeBlinkR": shut})


def stares(face):
    """Nobody blinks wide-eyed; a scowl is widened only to keep it open."""
    return face.get("eyeWidenL", 0.0) > 0.5 and not face.get("browDownL")


def moving(face, presets, loud=1.0):
    """What a held face is drawn doing: its lids coming down, and its mouth on
    each shape a line is spoken with. A face that rests shut needs none for a
    letter said with the lips together."""
    made = {}
    if not stares(face) and face.get("eyeBlinkL", 0.0) < 0.9:
        made["half"], made["shut"] = blinked(face, BLINK[0]), blinked(face, 1.0)
    for shape in "aeo":
        made[shape] = spoken(face, f"talk_{shape}", presets, loud)
    if face.get("jawOpen", 0.0) >= 0.08:
        made["m"] = over(loosened(face, 0.25), presets["talk_m"])
    return made


# How a face is sprung into, whatever it was before: how far the face is, how
# far the body is, and for how many pictures.
REACTION = [(0.55, 0.45, 1), (1.14, 1.15, 2), (1.06, 1.0, 3), (1.0, 0.55, 1), (1.0, 0.2, 1)]


def reaction(face, body):
    """The pictures of one, (controls, posture, how many of it)."""
    for t, lean, ticks in REACTION:
        gain = {"gain": t} if t > 1 else {}
        yield mixed({}, face, t), {**leant({}, body, lean), **gain}, ticks


def mouths(text):
    """A mouth shape for each picture of a line, two letters a picture."""
    shapes = []
    for word in text.lower().split():
        letters = [ch for ch in word if ch.isalnum()]
        for at in range(0, len(letters), 2):
            pair = letters[at : at + 2]
            shapes.append(next((SHAPES[c] for c in pair if c in SHAPES), "talk_e"))
        # Shut between words.
        shapes.append(None)
    return shapes


def timeline(beats, acting, presets, start=None, settle=False):
    """Every picture in order: (controls, posture). A performance loops, so the
    first beat is got to from the last, or from `start`; settled, the body
    comes back to how a still stands it at the end."""
    frames = []
    since_blink = 0.0

    def put(face, body, gain=1.0):
        frames.append((face, dict(body, **({"gain": gain} if gain != 1.0 else {}))))

    for n, beat in enumerate(beats):
        last, name = (start if n == 0 and start else beats[n - 1]["face"]), beat["face"]
        a, b = presets[last], presets[name]
        ab, bb = (acting.get(x, {}).get("body", {}) for x in (last, name))
        pace = beat.get("pace") or acting.get(name, {}).get("pace", "ease")
        if last != name:
            for t in PACES[pace]:
                put(mixed(a, b, t), leant(ab, bb, t), gain=round(max(1.0, t), 3))
        held = 0
        loud = 1.2 if pace == "snap" else 1.0
        for shape in mouths(beat.get("say", "")):
            # The head beats on the open vowels.
            nod = 2.2 if shape in ("talk_a", "talk_o") else 0.0
            put(spoken(b, shape, presets, loud), dict(bb, nod=bb.get("nod", 0) + nod) if nod else bb)
            held += 1
        total = held + max(1, round(beat.get("hold", 0.6) * FPS))
        wide = stares(b)
        while held < total:
            since_blink += 1 / FPS
            # Nobody blinks wide-eyed.
            if since_blink > BLINK_EVERY * 0.5 and not wide and total - held > len(BLINK) + 2 and held > 2:
                for shut in BLINK:
                    put(blinked(b, shut), bb)
                held += len(BLINK)
                since_blink = 0.0
                continue
            put(b, bb)
            held += 1
    if settle and frames:
        face, body = frames[-1]
        for t in SETTLE:
            frames.append((face, {k: round(v * (1 - t), 3) for k, v in body.items() if k != "gain"}))
    return frames


def swapped(beats, presets):
    """The same beats as they are shown now: a face, then the next."""
    frames = []
    for beat in beats:
        n = len(mouths(beat.get("say", ""))) + max(1, round(beat.get("hold", 0.6) * FPS))
        frames += [(presets[beat["face"]], {})] * n
    return frames
