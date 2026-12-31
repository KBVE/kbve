import { Vector3 } from 'three';
import type { Spot } from './dungeon';
import { Sense, State, next } from './mind';
import { CHAIN, COMES, LANDS, PICKS } from './swing';
import { Wary, type Blaze } from './wary';

export type Side = 'foe' | 'ally' | 'folk';
/** Whether those of two sides fight: foes are everyone else's. */
export const hostile = (a: Side, b: Side): boolean => (a === 'foe') !== (b === 'foe');
type On = number | 'player';

/** What is asked of a body that fights. */
export interface Fighter {
	readonly at: Vector3;
	readonly figure: { rotation: { y: number } };
	readonly hits: number;
	/** Who hit it last: another's number, or null for the player. */
	by: number | null;
	readonly armed: boolean;
	/** How far off its blows land best, in metres, and how many it has that follow on from one another. */
	readonly reach: number;
	readonly blows: number;
	/** How long it is still held up by what it struck, in seconds. */
	readonly stopped: number;
	/** For how long after a blow has put it off no other does, whoever's, in seconds, if that is not as for most. */
	readonly poise?: number;
	/** How fast what it does goes by, as a share, if the cold slows it. */
	readonly brisk?: number;
	/** Whether it goes ahead of the player and not behind them. */
	readonly scouts?: boolean;
	/** Whether it goes before the player, and foes would sooner have it than them. */
	readonly guards?: boolean;
	/** Whether its hands are empty, and whether it has a torch. */
	readonly bare?: boolean;
	readonly torch?: boolean;
	/** Whether it has a bow, and the arms to draw it. */
	readonly shoots?: boolean;
	/** Draws the bow: how far the shot has got, 0 to 1. */
	shoot?(t: number): void;
	/** What is in the hand beside its sword, or null if that hand is of no use; and how hot the sword is, 0 to 1. */
	readonly spare?: 'torch' | 'free' | null;
	readonly hot?: number;
	/** Holds its sword over its torch. */
	temper?(): void;
	/** Reaches for something at `at`, `much` of the way, 0 to 1. */
	grab?(at: Vector3, much: number): void;
	/** Kneels for something on the floor and gets up again: how far through that it is, 0 to 1. */
	stoop?(t: number): void;
	walk(way: Vector3 | null, pace: number): void;
	face(at: Vector3): void;
	/** How far its blow has got, 0 to 1, which it is of those in a row, and how high it is aimed, 0 to 1; or null for none. */
	raise(t: number | null, step?: number, high?: number): void;
}

/** What is fought but does not fight by these rules: it is met where its side is nearest. */
export interface Prize {
	near(from: Spot): Vector3;
	/** Whether it stands so low that a blow at a man's neck goes over it. */
	low?: boolean;
	guards?: boolean;
	/** Which way to get out of its way from `at`, or null where it is safe. */
	danger?(at: Vector3): Vector3 | null;
}

export interface Player {
	at: Vector3;
	yaw: number;
	dead: boolean;
}

/** A torch that lies about, or hangs on a wall, over `at`, at `hangs`. */
export interface Lure {
	readonly at: Vector3;
	readonly hangs?: Vector3;
	/** Given if it is no torch but something to be carried off while all is quiet: whether a body has room for it. */
	suits?(e: number): boolean;
}

/** What the fray knows of the level. */
export interface Level {
	sees(from: Vector3, to: Vector3): boolean;
	/** Which way `who` is to walk to get to `to`, or null if they are there or there is no way. */
	way(who: object, dt: number, from: Spot, to: Spot): Vector3 | null;
	/** Which way `who` is to walk to come after the player by where they went, or null if that is not known. */
	track?(who: object, dt: number, from: Vector3): Vector3 | null;
	/** Whether nothing that stands still is between two places. */
	free?(from: Spot, to: Spot): boolean;
	/** Where someone who goes up to `most` metres ahead of a player at `at`, who goes along `yaw`, would be. */
	ahead?(at: Spot, yaw: number, most: number): Spot | null;
	/** The torches there are for the taking; one is taken, and thrown at someone standing at `at`. */
	lures?(): Lure[];
	take?(e: number, lure: Lure): void;
	hurl?(e: number, at: Vector3): void;
	/** Looses an arrow at someone standing at `at`. */
	shoot?(e: number, at: Vector3): void;
	/** Where one who is after nobody is bound for, if anywhere. */
	bound?(e: number): Spot | null;
	/** What burns on the floor. */
	fires?(): readonly Blaze[];
}

/** How far off someone is noticed, how near without being looked at, and how long it takes. */
export const NOTICE = 9;
const HEARS = 2;
const TAKES = 0.7;
/** How long someone out of sight is still looked for, in seconds. */
const HUNTS = 6;
/** How fast they walk up to someone, on guard, stepping into a blow and back for one, and hurrying, in metres a second. */
export const PACE = 1.9;
const WARY = 1;
const LUNGE = 1.7;
const GIVES = 2.4;
const HURRY = 3.4;
/** How much faster they go for each metre they are behind, and how fast at most to catch up with the player. */
const GAINS = 1.4;
const RUN = 5;
/** Until when in a blow at the player it steps in: after that, backing off gets them out of it. */
const STEPS = 0.4;
/** How far past its reach a blow is begun, and kept up. */
const BEGINS = 0.25;
const KEEPS = 0.7;
/** How long a blow takes, how much quicker one that follows another winds up, and the rest after them, more for each. */
export const BLOW = 1.1;
const QUICK = 1.8;
const REST = 0.7;
const MORE = 0.45;
/** How far off those without the turn stand, how near they begin to, and how many may strike at a body, and at a beast, at once. */
const STANDS = 2.2;
const CLOSE = 2.8;
const TURNS = 2;
const ROUND = 3;
/** How long a blow puts someone off, how long before another of their own kind can again, and how long they get out of the way for. */
const REELS = 0.35;
const POISE = 1.4;
const DODGES = 0.45;
const SEEN = 0.22;

/** How far off a torch is gone for, how near it is then picked up, and how near will do where there is no nearer way, in metres. */
const TEMPTS = 6;
/** How far from the player allies go for one. */
const STRAYS = 6;
const NEXT_TO = 0.45;
const ALMOST = 1;
/** How long that takes, and how long one that cannot be got to puts them off, in seconds. */
const STOOPS = 1.3;
const BORED = 4;
/** How many in ten who have a torch throw it, from how far off at least, which of their blows that looks like, and when in it they let go. */
const THROWS = 0.5;
const FAR = 2.8;
const OVERARM = 2;
const LETS_GO = 0.6;
/** How long a shot takes, and the rest after it and as much again at random, in seconds; and how far off those with a bow like to be, in metres. */
export const SHOT = 2;
const LOWERS = 0.8;
const RANGE = 6.5;
/** How far off whom they are after must be for allies to begin to heat their swords, how hot is enough, and how long until they do so again, in seconds. */
const AFAR = 3.6;
const HOT = 0.97;
const AGAIN = 12;

/** How much higher or lower someone may be and still be seen or heard: no less than a cavern's shelves, in metres. */
const LEVEL = 2.4;

/** How long a foe goes after a noise, how near it goes, and how long it then stays, in seconds and metres. */
const LISTENS = 14;
const LOOKS = 0.9;
const STAYS = 2.5;

/** How much nearer another must be before it is fought instead. */
const NEARER = 0.6;
/** How long whoever struck it is fought before anyone nearer, in seconds. */
const GRUDGE = 5;
/** How far from the player an ally will go to fight, and how near it comes back before it does again. */
const LEASH = 9;
const BACK = 6;
/** How far from the player one who comes after them by their track is on their own, and how near them a foe after them is then fought, in metres. */
const ALONE = 12;
const BESET = 3.5;
/** How long one who is called to the player leaves a fight for that, in seconds, and how near they come, in metres. */
const SUMMONED = 4;
const BY = 4;
/** How much further off, in metres, an ally counts a foe that another ally is on, and the one the player is at. */
const TAKEN = 5;
const THEIRS = 4;
/** How near a foe is the player's own. */
const AT = 4;
/** How far apart those on one side keep, how near is too near to strike, and how far allies keep out of the player's way. */
const GAP = 1.5;
const TIGHT = 0.75;
const ASIDE = 1.15;
const HIDES = 0.6;
/** How long they wait for room, in seconds. */
const WAITS = 1;
/** Where allies walk: to the player's side and behind them; how far off they set out, and how near one another they part. */
const FLANK = 2.4;
const BEHIND = 2.6;
/** How far ahead of the player those who guard them go, how little to the side they may be for that, and how much further than others they go to fight. */
const VAN = 1.4;
const WIDE = 0.6;
const WARDS = 3;
/** How near a guard draws a foe, how much of the way to one it then counts, and how much of the way to whoever is on the player a guard does. */
export const DRAWN = 8;
export const DRAWS = 0.45;
const PEELS = 0.5;
/** How near the player they never stay, and how far they are from their place when both are kept to. */
const ROOM = 2;
const OFF = Math.hypot(FLANK, BEHIND);
/** How much of that there may be room for, and how far behind one another they then go. */
const NARROWS = [1, 0.8, 0.6, 0.3];
const FILE = 1.4;
const COMES_ALONG = 5;
/** How far from their place they set out while the player walks, and how fast that is, in metres a second. */
const LAGS = 0.7;
const WALKS = 0.5;
/** How far round the player turns at once to have turned back, in radians. */
const ABOUT_FACE = 2;
/** How far to the side of the player's way is out of it. */
const CLEARS = [FLANK, 1.6, 1.2];
/** How far over on the other's side the allies are before they change sides. */
const SWAPS = 1;
const PARTS = 1.2;
const THERE = 0.3;
/** How far ahead of the player a scout goes, how much further off than others it fights, how far the player goes and turns before it goes on, and how near it lets them come. */
const SCOUTS = 7;
const RANGES = 6;
const GOES_ON = 0.8;
const VEERS = 0.6;

const UP = new Vector3(0, 1, 0);
const turned = (from: number, to: number) => Math.abs(Math.atan2(Math.sin(to - from), Math.cos(to - from)));
const gap = (a: Spot, b: Spot) => Math.hypot(b.x - a.x, b.z - a.z);

interface Mind {
	body: Fighter;
	state: State;
	on: On | null;
	grudge: number;
	/** Hits it had when it last looked, and how long since one put it off. */
	hits: number;
	since: number;
	noticed: number;
	hunts: number;
	rest: number;
	/** What is left of what it is doing, in seconds. */
	left: number;
	blow: number;
	/** Which blow of how many in a row. */
	step: number;
	high: number;
	most: number;
	waits: number;
	feared: number;
	flees: Vector3 | null;
	/** Which way round it drifts while on guard, and for how long. */
	drift: number;
	drifts: number;
	coming: boolean;
	/** Where a scout is on its way to, and where the player was and went when it set out. */
	post: { to: Spot; by: Spot; yaw: number } | null;
	recalled: boolean;
	/** For how much longer it is on its way to the player, who called, in seconds. */
	summoned: number;
	/** The torch it is after, how long it looks for none, whether it means to throw the one it has, and whether that has left its hand. */
	lure: Lure | null;
	bored: number;
	throws: boolean;
	hurled: boolean;
	/** What it reaches for on a wall, and how long until it heats its sword again. */
	grabs: Vector3 | null;
	heated: number;
	/** Where it heard something, and how much longer it goes to look, in seconds. */
	heard: { at: Vector3; left: number } | null;
}

/** Whom someone is after, as they are this frame. */
interface Mark {
	at: Vector3;
	far: number;
	sees: boolean;
	dead: boolean;
	prize: Prize | null;
}

/** Everyone who fights: whom, whose turn it is, and where each stands to do it. */
export class Fray {
	private readonly minds = new Map<number, Mind>();
	private bodies: ReadonlyMap<number, Fighter> = new Map();
	private prizes: ReadonlyMap<number, Prize> = new Map();
	private player!: Player;
	/** How fast the player goes, and the way they last went. */
	private going = { pace: 0, yaw: NaN, from: new Vector3(NaN) };
	/** Which side of the player the first ally goes on, 1 for the left. */
	private hand = 1;
	private readonly wary: Wary;

	constructor(
		private readonly side: (e: number) => Side,
		private readonly level: Level,
		private readonly random: () => number = Math.random,
	) {
		this.wary = new Wary(() => level.fires?.() ?? [], random, (from, to) => level.free?.(from, to) ?? true);
	}

	/** Whether nobody is after anybody. */
	get calm(): boolean {
		return [...this.minds.values()].every((m) => m.on === null || m.hunts <= 0);
	}

	/** What a body is doing, and whom it is after. */
	mind(e: number): { state: State; on: On | null } | undefined {
		return this.minds.get(e);
	}

	/** Allies called away: each finishes what it is picking up, and takes up nothing new. */
	readonly called = new Set<number>();

	/** Allies who leave for good, and where to. */
	readonly leaves = new Map<number, Spot>();

	/** Has an ally come to the player's side, out of a fight too. */
	summon(e: number): void {
		const mind = this.minds.get(e);
		if (mind) [mind.summoned, mind.lure, mind.coming] = [SUMMONED, null, true];
	}

	/** A place up to `most` metres from the player by the way there, more or less along `yaw`. */
	off(yaw: number, most: number): Spot | null {
		return this.player ? (this.level.ahead?.(this.player.at, yaw, most) ?? null) : null;
	}

	/** Whether a body is on its way to pick something up, or carry it off. */
	busy(e: number): boolean {
		return !!this.minds.get(e)?.lure;
	}

	/** Has a body go for the player next, whoever is nearer. */
	seeks(e: number): void {
		const mind = this.minds.get(e);
		if (mind) [mind.on, mind.grudge, mind.rest, mind.left, mind.since] = ['player', GRUDGE, 0, 0, 0];
	}

	/** Puts a body off the blow it is at for `long` seconds: it was turned aside. */
	turn(e: number, long = REELS * 1.6): void {
		const mind = this.minds.get(e);
		if (!mind) return;
		[mind.state, mind.left, mind.rest, mind.since] = [State.Reel, long, REST, 0];
	}

	/** One frame for all who stand. What has fallen or gone is left out of `bodies`, and is forgotten. */
	update(dt: number, bodies: ReadonlyMap<number, Fighter>, player: Player, prizes: ReadonlyMap<number, Prize> = new Map()): void {
		[this.bodies, this.player, this.prizes] = [bodies, player, prizes];
		this.track(dt);
		for (const e of this.minds.keys()) if (!bodies.has(e)) this.minds.delete(e);
		for (const [e, body] of bodies)
			// A number is given out again as soon as whoever had it is gone.
			if (this.minds.get(e)?.body !== body) this.minds.set(e, this.born(body));
		const marks = new Map<number, Mark>();
		const struck = new Set<number>();
		for (const [e, mind] of this.minds) {
			if (mind.body.hits > mind.hits && this.harmed(e, mind)) struck.add(e);
			const was = mind.on;
			mind.on = this.choose(dt, e, mind);
			if (mind.on === null) {
				if (was !== null) mind.noticed = mind.hunts = 0;
				continue;
			}
			const mark = this.mark(mind.body, mind.on);
			marks.set(e, mark);
			this.notice(dt, e, mind, mark, struck.has(e));
		}
		const turns = this.turns(marks);
		for (const [e, mind] of this.minds) {
			const mark = marks.get(e);
			mind.state = this.enter(mind, next(mind.state, this.senses(dt, e, mind, mark, turns.has(e), struck.has(e))));
			this.act(dt, e, mind, mark);
		}
	}

	private track(dt: number): void {
		const { going, player } = this;
		if (Number.isNaN(going.yaw)) going.yaw = player.yaw;
		if (dt && !Number.isNaN(going.from.x)) {
			const [x, z] = [player.at.x - going.from.x, player.at.z - going.from.z];
			const pace = Math.hypot(x, z) / dt;
			// One put somewhere else did not walk there.
			if (pace < RUN * 2) going.pace += (pace - going.pace) * (1 - Math.exp(-dt * 8));
			if (pace > WALKS && pace < RUN * 2) {
				const to = Math.atan2(-x, -z);
				const off = Math.atan2(Math.sin(to - going.yaw), Math.cos(to - going.yaw));
				// Swung round by degrees their places would cross the player's way.
				going.yaw += off * (Math.abs(off) > ABOUT_FACE ? 1 : 1 - Math.exp(-dt * 4));
			}
		}
		if (dt || Number.isNaN(going.from.x)) going.from.copy(player.at);
	}

	private born(body: Fighter): Mind {
		const { hits } = body;
		return { body, state: State.Idle, on: null, grudge: 0, hits, since: Infinity, noticed: 0, hunts: 0, rest: 0, left: 0, blow: 0, step: 0, high: 0, most: 1, waits: 0, feared: 0, flees: null, drift: 0, drifts: 0, coming: false, post: null, recalled: false, summoned: 0, lure: null, bored: 0, throws: false, hurled: false, grabs: null, heated: 0, heard: null };
	}

	/** Turns it on whoever struck it. Returns whether that puts it off what it is doing. */
	private harmed(e: number, mind: Mind): boolean {
		const { body } = mind;
		mind.hits = body.hits;
		const who = body.by ?? 'player';
		const other = who === 'player' ? this.side(e) === 'foe' : hostile(this.side(who), this.side(e));
		const firm = !!body.poise && mind.since < body.poise && this.there(mind.on);
		if (other && !firm && this.there(who)) [mind.on, mind.grudge] = [who, GRUDGE];
		mind.hunts = HUNTS;
		return (body.by === null && !body.poise) || mind.since > (body.poise ?? POISE);
	}

	private there(on: On | null): on is On {
		return on === 'player' ? !this.player.dead : on !== null && (this.bodies.has(on) || this.prizes.has(on));
	}

	/** How high to aim at them. */
	private high(on: On | null): number {
		const much = this.random();
		return typeof on === 'number' && this.prizes.get(on)?.low ? 0 : much;
	}

	private spot(on: On, from: Spot): Vector3 {
		return on === 'player' ? this.player.at : (this.prizes.get(on)?.near(from) ?? this.bodies.get(on)!.at);
	}

	private mark(body: Fighter, on: On): Mark {
		const at = this.spot(on, body.at);
		const far = gap(body.at, at);
		const dead = on === 'player' && this.player.dead;
		return { at, far, dead, sees: !dead && far < NOTICE && Math.abs(at.y - body.at.y) < LEVEL && this.level.sees(body.at, at), prize: on === 'player' ? null : (this.prizes.get(on) ?? null) };
	}

	private notice(dt: number, e: number, mind: Mind, { at, far, sees, dead }: Mark, struck: boolean): void {
		const { body } = mind;
		mind.hunts -= dt;
		if (dead) mind.hunts = mind.noticed = 0;
		else if (struck || (sees && (this.side(e) !== 'foe' || mind.hunts > 0))) mind.hunts = HUNTS;
		else {
			const aware = sees && (far < HEARS || turned(body.figure.rotation.y, Math.atan2(at.x - body.at.x, at.z - body.at.z)) < 1.5);
			mind.noticed = aware ? mind.noticed + dt : 0;
			if (mind.noticed > TAKES) mind.hunts = HUNTS;
		}
	}

	/** Whose turn it is to strike: those at it already, then the nearest. */
	private turns(marks: ReadonlyMap<number, Mark>): Set<number> {
		const by = new Map<On, number[]>();
		for (const [e, { on, hunts, rest, body }] of this.minds) if (on !== null && marks.has(e) && hunts > 0 && rest <= 0 && body.armed && !(body.shoots && marks.get(e)!.far > CLOSE)) by.set(on, [...(by.get(on) ?? []), e]);
		const turn = new Set<number>();
		const order = (e: number) => (this.minds.get(e)!.state & (State.Strike | State.Hurl) ? -1 : marks.get(e)!.far);
		for (const [on, all] of by) {
			const many = on !== 'player' && this.prizes.has(on) ? ROUND : TURNS;
			for (const e of all.sort((a, b) => order(a) - order(b)).slice(0, many)) turn.add(e);
		}
		return turn;
	}

	/** Picks the torch it goes for: the nearest that nobody else is after. */
	private tempt(dt: number, e: number, mind: Mind, mark?: Mark): void {
		const { body } = mind;
		mind.bored -= dt;
		const all = (this.level.lures?.() ?? []).filter((l) => l.hangs || !this.wary.burns(l.at));
		if (mind.lure && !all.includes(mind.lure)) mind.lure = null;
		if (mind.state === State.Fetch && mind.left > 0) return;
		const ally = this.side(e) === 'ally';
		const fights = !!mark && !mark.dead && mind.hunts > 0;
		// Foes want one to fight with, and allies have one in hand before they do.
		const quiet = this.calm;
		const suits = (l: Lure) => (l.suits ? ally && quiet && body.armed && l.suits(e) : !ally || body.spare === 'free');
		const wants = ally ? !fights && !mind.recalled : !!body.bare && fights;
		if (!wants || (mind.lure && !suits(mind.lure)) || mind.bored > 0 || (mind.lure && ally && gap(mind.lure.at, this.player.at) > STRAYS * 1.4)) return void (mind.lure = null);
		if (mind.lure || this.called.has(e) || this.leaves.has(e)) return;
		const taken = new Set([...this.minds.values()].map((m) => m.lure));
		const far = (l: Lure) => gap(l.at, body.at);
		mind.lure = all.filter((l) => !taken.has(l) && suits(l) && (ally ? gap(l.at, this.player.at) < STRAYS && this.level.sees(body.at, l.at) : !l.hangs) && far(l) < TEMPTS && Math.abs(l.at.y - body.at.y) < 0.6).sort((a, b) => far(a) - far(b))[0] ?? null;
	}

	private senses(dt: number, e: number, mind: Mind, mark: Mark | undefined, turn: boolean, struck: boolean): number {
		const { body, state } = mind;
		mind.since += dt;
		mind.rest -= dt;
		mind.left -= dt;
		this.tempt(dt, e, mind, mark);
		let on = 0;
		const add = (holds: boolean, sense: number) => void (on |= holds ? sense : 0);
		add(struck, Sense.Struck);
		add(body.armed, Sense.Armed);
		add(mind.rest <= 0, Sense.Rested);
		add(turn, Sense.Turn);
		add(this.side(e) === 'ally', Sense.Called);
		if (mark && !mark.dead && mind.hunts > 0) {
			const near = mark.far < body.reach + BEGINS;
			const room = this.mates(e).every((m) => gap(m.body.at, body.at) > TIGHT) && (this.side(e) === 'foe' || Math.abs(this.hides(body.at, mark.at).off) > HIDES);
			mind.waits = near && !room ? mind.waits + dt : 0;
			add(true, Sense.Prey);
			add(mark.sees, Sense.Sees);
			add(mark.far < CLOSE, Sense.Close);
			add(!!body.shoots && mark.far > CLOSE, Sense.Ranged);
			add(!!body.torch && mind.throws && mark.far > FAR, Sense.Aims);
			add(near && (room || mind.waits > WAITS), Sense.Near);
		}
		add(mind.lure !== null, Sense.Lure);
		mind.heated -= dt;
		if (mark && body.spare === 'torch') add((body.hot ?? 0) < HOT && (state === State.Temper ? mark.far > CLOSE : mark.far > AFAR && mind.heated <= 0), Sense.Cold);
		const flees = this.side(e) === 'ally' ? [...this.prizes.values()].map((p) => p.danger?.(body.at) ?? null).find((way) => way) : null;
		mind.feared = flees ? mind.feared + dt : 0;
		if (flees && mind.feared > SEEN) mind.flees = flees;
		add(!!flees && mind.feared > SEEN, Sense.Danger);
		add(state & (State.Strike | State.Hurl | State.Shoot) ? mind.blow < 1 && !!mark && !mark.dead : mind.left > 0, Sense.Busy);
		return on;
	}

	private enter(mind: Mind, to: State): State {
		const { state: from, body } = mind;
		if (to === State.Reel && (from !== State.Reel || mind.since > 0.1)) [mind.left, mind.rest] = from === State.Reel && mind.left > 0 ? [mind.left, mind.rest] : [REELS, REST / 2];
		if (to === State.Dodge) mind.left = from === State.Dodge ? mind.left : DODGES;
		if (to === State.Fetch && from !== State.Fetch) mind.left = 0;
		if (from === State.Temper && to !== from) mind.heated = AGAIN;
		if (to === State.Shoot && from !== State.Shoot) [mind.blow, mind.hurled] = [0, false];
		if (to === State.Hurl && from !== State.Hurl) [mind.blow, mind.hurled] = [0, false];
		if (from & (State.Strike | State.Hurl) && to !== from) mind.rest = Math.max(mind.rest, REST / 2);
		if (to === State.Strike && from !== State.Strike) [mind.blow, mind.step, mind.high, mind.most] = [0, 0, this.high(mind.on), 1 + Math.floor(this.random() * body.blows)];
		if (to === State.Reel && from !== State.Reel) mind.since = 0;
		return to;
	}

	/** Has a body walk, but not into fire. */
	private go(dt: number, body: Fighter, way: Vector3 | null, pace: number): void {
		const to = this.wary.step(body, dt, body.at, way);
		body.walk(to, to && to !== way ? Math.max(pace, PACE) : pace);
	}

	private act(dt: number, e: number, mind: Mind, mark?: Mark): void {
		const { body, state } = mind;
		if (state === State.Strike) return this.strike(dt, mind, mark!);
		if (state === State.Hurl) return this.hurl(dt, e, mind, mark!);
		if (state === State.Shoot) return this.shoot(dt, e, mind, mark!);
		body.raise(null);
		if (state === State.Hunt) {
			const to = mark!.sees ? this.place(e, mind, mark!, body.reach) : mark!.at;
			const hurry = this.side(e) !== 'foe' ? Math.max(0, mark!.far - STANDS) * GAINS : 0;
			this.go(dt, body, this.level.way(body, dt, body.at, to), Math.min(HURRY, PACE + hurry));
			if (mark!.sees && mark!.far < STANDS) body.face(mark!.at);
		} else if (state === State.Guard) this.guard(dt, e, mind, mark!);
		else if (state === State.Fetch) this.fetch(dt, e, mind);
		else if (state === State.Temper) {
			this.go(dt, body, null, 0);
			body.face(mark!.at);
			body.temper?.();
		} else if (state === State.Dodge) this.go(dt, body, mind.flees, HURRY);
		else if (state === State.Follow) this.follow(dt, e, mind);
		else this.look(dt, e, mind);
	}

	/** Goes to see what it heard, if it did, or on its way. */
	private look(dt: number, e: number, mind: Mind): void {
		const { body, heard } = mind;
		if (!heard) {
			const to = this.level.bound?.(e);
			// Where no ways are known it goes straight on.
			return this.go(dt, body, to ? (this.level.way(body, dt, body.at, to) ?? new Vector3(to.x - body.at.x, 0, to.z - body.at.z).normalize()) : null, PACE);
		}
		heard.left -= dt;
		const there = gap(body.at, heard.at) < LOOKS;
		if (there) heard.left = Math.min(heard.left, STAYS);
		if (heard.left <= 0) mind.heard = null;
		this.go(dt, body, there ? null : this.level.way(body, dt, body.at, heard.at), PACE);
	}

	/** Has every foe within `far` of a noise at `at` that is after nobody go and look there. */
	rumour(at: Vector3, far: number): void {
		for (const [e, mind] of this.minds) if (this.side(e) === 'foe' && mind.hunts <= 0 && Math.abs(mind.body.at.y - at.y) < LEVEL && gap(mind.body.at, at) < far) mind.heard = { at: at.clone(), left: LISTENS };
	}

	/** Steps in until the blow can reach, keeping its eyes on them until the arm comes down: then it can be stepped round. */
	private strike(dt: number, mind: Mind, { at, far, sees }: Mark): void {
		const { body } = mind;
		const was = mind.blow;
		mind.blow += (((body.stopped > 0 ? dt * 0.1 : dt) * (body.brisk ?? 1)) / BLOW) * (mind.step && was < COMES ? QUICK : 1);
		if (was < CHAIN && mind.blow >= CHAIN && mind.step + 1 < mind.most && sees && far < body.reach + KEEPS) [mind.blow, mind.step, mind.high] = [0, mind.step + 1, this.high(mind.on)];
		if (mind.blow >= 1) mind.rest = REST + MORE * mind.step;
		const off = far - body.reach;
		if (mind.blow < LANDS) {
			this.go(dt, body, mind.blow < (mind.on === 'player' ? STEPS : LANDS) && Math.abs(off) > 0.05 ? new Vector3(at.x - body.at.x, 0, at.z - body.at.z).normalize().multiplyScalar(Math.sign(off)) : null, Math.min(off < 0 ? GIVES : LUNGE, Math.abs(off) * 12));
			const { y } = body.figure.rotation;
			body.face(mind.blow < COMES ? at : new Vector3(body.at.x + Math.sin(y), body.at.y, body.at.z + Math.cos(y)));
		} else this.go(dt, body, null, 0);
		body.raise(mind.blow < 1 ? mind.blow : null, mind.step, mind.high);
	}

	private hurl(dt: number, e: number, mind: Mind, { at }: Mark): void {
		const { body } = mind;
		mind.blow += (dt * (body.brisk ?? 1)) / BLOW;
		this.go(dt, body, null, 0);
		body.face(at);
		if (!mind.hurled && mind.blow >= LETS_GO) {
			mind.hurled = true;
			this.level.hurl?.(e, at);
		}
		if (mind.blow >= 1) mind.rest = REST;
		body.raise(mind.blow < 1 ? mind.blow : null, OVERARM, 0);
	}

	/** Draws and looses, if there is still someone to be seen by then. */
	private shoot(dt: number, e: number, mind: Mind, { at, sees }: Mark): void {
		const { body } = mind;
		mind.blow += (dt * (body.brisk ?? 1)) / SHOT;
		this.go(dt, body, null, 0);
		body.face(at);
		if (!mind.hurled && mind.blow >= LANDS) {
			mind.hurled = true;
			if (sees) this.level.shoot?.(e, at);
		}
		if (mind.blow >= 1) mind.rest = LOWERS * (1 + this.random());
		else body.shoot?.(mind.blow);
	}

	/** Goes to a torch, and bends down or reaches up for it. */
	private fetch(dt: number, e: number, mind: Mind): void {
		const { body, lure } = mind;
		if (mind.left > 0) {
			this.go(dt, body, null, 0);
			const t = 1 - mind.left / STOOPS;
			if (mind.grabs) {
				body.face(mind.grabs);
				body.grab?.(mind.grabs, Math.sin(Math.PI * t));
			} else body.stoop?.(t);
			if (!lure || t < (mind.grabs ? 0.5 : PICKS)) return;
			this.level.take?.(e, lure);
			if (!lure.suits) mind.throws = this.random() < THROWS;
			mind.lure = null;
			return;
		}
		if (!lure) return this.go(dt, body, null, 0);
		const far = gap(lure.at, body.at);
		const way = far < NEXT_TO ? null : this.level.way(body, dt, body.at, lure.at);
		this.go(dt, body, way, HURRY);
		if (way) return;
		if (far < ALMOST) [mind.left, mind.grabs] = [STOOPS, lure.hangs ?? null];
		else [mind.lure, mind.bored] = [null, BORED];
	}

	/** Stands off facing them, and drifts round them one way or the other. */
	private guard(dt: number, e: number, mind: Mind, mark: Mark): void {
		const { body } = mind;
		mind.drifts -= dt;
		if (mind.drifts <= 0) [mind.drift, mind.drifts] = [Math.floor(this.random() * 3) - 1, 0.8 + this.random() * 1.6];
		const to = this.place(e, mind, mark, body.shoots ? Math.max(STANDS, Math.min(RANGE, mark.far)) : STANDS, mind.drift * 0.5);
		const far = gap(body.at, to);
		this.go(dt, body, far > 0.15 ? this.level.way(body, dt, body.at, to) : null, Math.min(WARY, (far - 0.1) * 2.5));
		body.face(mark.at);
	}

	private mates(e: number): Mind[] {
		const { on } = this.minds.get(e)!;
		return [...this.minds].filter(([m, mind]) => m !== e && mind.on === on && this.side(m) === this.side(e)).map(([, mind]) => mind);
	}

	/** How far to the side of the player's view of `at` someone stands, and the way that view goes; nowhere near it behind either. */
	private hides(from: Vector3, at: Vector3): { off: number; line: Vector3 } {
		const { at: eye } = this.player;
		const line = new Vector3(at.x - eye.x, 0, at.z - eye.z);
		const long = line.length() || 1;
		line.divideScalar(long);
		const [x, z] = [from.x - eye.x, from.z - eye.z];
		const along = x * line.x + z * line.z;
		return { line, off: along > 0 && along < long ? x * line.z - z * line.x : Infinity };
	}

	/** Where to stand, `far` from whom it is after: on its own side of them, away from its mates, and out of the player's way. */
	private place(e: number, { body, on }: Mind, { at, prize }: Mark, far: number, round = 0): Vector3 {
		const from = body.at.clone().sub(at).applyAxisAngle(UP, round).add(at);
		const start = from.clone();
		const push = (x: number, z: number, much: number) => {
			const long = Math.hypot(x, z);
			// Two in one place go opposite ways.
			if (long < 1e-3) from.x += e % 2 ? much : -much;
			else from.add(new Vector3((x / long) * much, 0, (z / long) * much));
		};
		for (const m of this.mates(e)) {
			const near = gap(m.body.at, start);
			if (near < GAP) push(start.x - m.body.at.x, start.z - m.body.at.z, GAP - near);
		}
		if (this.side(e) !== 'foe') {
			const { off, line } = this.hides(start, at);
			const own = this.hides(body.at, at).off;
			const way = Math.sign(Math.abs(own) < Infinity ? own : off) || (e % 2 ? 1 : -1);
			if (off < Infinity && off * way < ASIDE) push(line.z * way, -line.x * way, ASIDE - off * way);
		}
		const to = prize ? this.spot(on!, from) : at;
		const out = from.sub(to).setY(0);
		if (out.lengthSq() < 1e-6) out.set(0, 0, 1);
		return out.normalize().multiplyScalar(far).add(to);
	}

	/** Each ally has a place by the player, and walks in it as fast as they do. It goes there when left behind, or when another is too near. */
	private follow(dt: number, e: number, mind: Mind): void {
		const { body } = mind;
		const off = this.leaves.get(e);
		if (off) return this.go(dt, body, this.level.way(body, dt, body.at, off), HURRY);
		if (body.scouts && !(mind.summoned > 0) && this.scout(dt, mind)) return;
		const { at } = this.player;
		const { pace, yaw } = this.going;
		const allies = [...this.minds].filter(([m, o]) => m === e || (this.side(m) === 'ally' && !o.body.scouts));
		const mine = allies.findIndex(([m]) => m === e);
		const [x, z] = [body.at.x - at.x, body.at.z - at.z];
		const ahead = -x * Math.sin(yaw) - z * Math.cos(yaw);
		const walks = pace > WALKS;
		// Whoever the player walks towards steps aside and is passed, rather than going round them.
		const across = Math.abs(x * Math.cos(yaw) - z * Math.sin(yaw));
		const aside = walks && ahead > 1 - BEHIND && !(body.guards && across > FLANK * WIDE - THERE) ? this.aside(e, ahead, allies) : null;
		if (mine === 0) {
			const right = (o: Mind) => (o.body.at.x - at.x) * Math.cos(yaw) - (o.body.at.z - at.z) * Math.sin(yaw);
			const over = right(mind) - (allies[1] ? right(allies[1][1]) : 0);
			if (over * this.hand > SWAPS) this.hand = -this.hand;
		}
		const by = (nth: number, wide: number, back: number) => {
			const side = (nth % 2 ? 1 : -1) * this.hand * FLANK * wide;
			return { x: at.x + side * Math.cos(yaw) + back * Math.sin(yaw), z: at.z - side * Math.sin(yaw) + back * Math.cos(yaw) };
		};
		// Where there is no room beside one another they go in file.
		const place = (wide: number) => by(mine, wide, BEHIND + Math.floor(mine / 2) * FILE + (1 - wide) * FILE * mine);
		const nth = allies.filter(([, o]) => o.body.guards).findIndex(([m]) => m === e);
		const van = body.guards ? NARROWS.filter((wide) => wide >= WIDE).map((wide) => by(nth, wide, -VAN - Math.floor(nth / 2) * FILE)) : [];
		const to = aside ?? [...van, ...NARROWS.map(place)].find((p) => this.level.free?.(at, p) ?? true) ?? (walks ? null : this.beside(e, allies)) ?? place(0);
		const far = gap(body.at, at);
		const behind = gap(body.at, to);
		const tight = allies.some(([m, o]) => m !== e && gap(o.body.at, body.at) < PARTS);
		if (far > COMES_ALONG || far < ROOM || tight || (walks && behind > LAGS)) mind.coming = true;
		if (!walks && behind < THERE) mind.coming = false;
		let way = mind.coming ? this.level.way(body, dt, body.at, to) : null;
		let fast = aside ? Math.min(PACE, behind * 4) : pace + (behind - THERE / 2) * GAINS;
		// Their place may be in a wall, or beyond one.
		if (mind.coming && !way && !aside && far > OFF + THERE) {
			way = this.level.way(body, dt, body.at, at) ?? this.level.track?.(body, dt, body.at) ?? null;
			fast = pace + (far - OFF) * GAINS;
		}
		if (!way && !walks) mind.coming = false;
		this.go(dt, body, way, Math.min(RUN, Math.max(walks ? 0 : THERE, fast)));
	}

	/** Goes on ahead of the player, and waits there for them. Returns whether there is anywhere to go. */
	private scout(dt: number, mind: Mind): boolean {
		const { body, post } = mind;
		const { at } = this.player;
		const { pace, yaw } = this.going;
		if (!post || gap(post.by, at) > GOES_ON || (pace > WALKS && turned(post.yaw, yaw) > VEERS)) {
			const to = this.level.ahead?.(at, yaw, SCOUTS);
			if (!to) return false;
			mind.post = { to, by: { x: at.x, z: at.z }, yaw };
		}
		const { to } = mind.post!;
		const behind = gap(body.at, to);
		let way = behind > THERE ? this.level.way(body, dt, body.at, to) : null;
		if (!way && gap(body.at, at) > ALONE) way = this.level.track?.(body, dt, body.at) ?? null;
		this.go(dt, body, way, Math.min(RUN, Math.max(PACE, pace + (behind - 1) * GAINS)));
		if (!way) body.face(new Vector3(at.x, at.y, at.z));
		return true;
	}

	/** The nearest place with room round a player who stands with their back to a wall. */
	private beside(e: number, allies: [number, Mind][]): Spot | null {
		const { at } = this.player;
		const { body } = this.minds.get(e)!;
		const others = allies.filter(([m]) => m !== e);
		const all = Array.from({ length: 12 }, (_, i) => ({ x: at.x + Math.sin((i * Math.PI) / 6) * OFF, z: at.z + Math.cos((i * Math.PI) / 6) * OFF }));
		const free = all.filter((p) => (this.level.free?.(at, p) ?? true) && others.every(([, o]) => gap(o.body.at, p) > PARTS + THERE));
		return free.sort((a, b) => gap(a, body.at) - gap(b, body.at))[0] ?? null;
	}

	/** The nearest place out of the way of a player who walks towards an ally, on whichever side has room. */
	private aside(e: number, ahead: number, allies: [number, Mind][]): Spot | null {
		const { at } = this.player;
		const { yaw } = this.going;
		const { body } = this.minds.get(e)!;
		let best: Spot | null = null;
		for (const side of [-1, 1])
			for (const wide of CLEARS)
				for (const on of [0, FILE, -FILE]) {
					const [r, f] = [side * wide, ahead + on];
					const p = { x: at.x + r * Math.cos(yaw) - f * Math.sin(yaw), z: at.z - r * Math.sin(yaw) - f * Math.cos(yaw) };
					if (best && gap(p, body.at) >= gap(best, body.at)) continue;
					if (allies.some(([m, o]) => m !== e && gap(o.body.at, p) < PARTS)) continue;
					if (this.level.free?.(body.at, p) ?? true) best = p;
				}
		return best;
	}

	private choose(dt: number, me: number, mind: Mind): On | null {
		const { body } = mind;
		const { bodies, player, prizes } = this;
		const side = this.side(me);
		mind.grudge -= dt;
		const held = this.there(mind.on) ? mind.on : null;
		if (side === 'ally') {
			if (this.leaves.has(me)) return null;
			const far = gap(player.at, body.at);
			mind.summoned = far < BY ? 0 : mind.summoned - dt;
			mind.recalled = mind.summoned > 0 || far > (mind.recalled ? BACK : LEASH) + (body.scouts ? RANGES : body.guards ? WARDS : 0);
			if (mind.recalled && !(this.level.track && far > ALONE && mind.summoned <= 0 && this.beset(me, body.at))) return null;
		}
		if (held !== null && mind.grudge > 0) return held;

		const cost = (e: On, at: Vector3) => {
			const far = gap(body.at, at);
			if (e === 'player') return far;
			if (side === 'foe') return far < DRAWN && (bodies.get(e) ?? prizes.get(e))?.guards ? far * DRAWS : far;
			return far * (body.guards && this.minds.get(e)?.on === 'player' ? PEELS : 1) + this.left(me, e);
		};
		const spot = held !== null ? this.spot(held, body.at) : null;
		const still = spot && this.level.sees(body.at, spot);
		// Anyone new has to be clearly nearer, or they would turn from one to the other.
		const least = held !== null && still ? cost(held, spot) * NEARER : Infinity;
		const others: [number, On, Vector3][] = [];
		const add = (e: On, at: Vector3) => e !== held && gap(body.at, at) < NOTICE && others.push([cost(e, at), e, at]);
		for (const [e, b] of bodies) if (hostile(this.side(e), side)) add(e, b.at);
		for (const [e, p] of prizes) if (hostile(this.side(e), side)) add(e, p.near(body.at));
		if (side === 'foe' && !player.dead) add('player', player.at);
		others.sort((a, b) => a[0] - b[0]);
		for (const [much, e, at] of others) {
			if (much > least) break;
			if (this.level.sees(body.at, at)) return e;
		}
		// An ally does not go looking for those it cannot see.
		return side !== 'foe' && !still ? null : held;
	}

	/** Whether a foe that is after one stands by them. */
	private beset(me: number, at: Vector3): boolean {
		for (const [e, m] of this.minds) if (m.on === me && hostile(this.side(e), this.side(me)) && gap(m.body.at, at) < BESET) return true;
		return false;
	}

	/** How much an ally would rather leave a foe to whoever is at it already. */
	private left(me: number, foe: number): number {
		// There is room for everyone round it.
		if (this.prizes.has(foe)) return 0;
		let much = 0;
		for (const [e, m] of this.minds) if (e !== me && m.on === foe && this.side(e) === 'ally') much += TAKEN;
		const far = (b: Fighter) => gap(b.at, this.player.at);
		const own = far(this.bodies.get(foe)!);
		if (own < AT && !this.bodies.get(me)?.guards && [...this.bodies].every(([e, b]) => e === foe || this.side(e) === 'ally' || far(b) >= own)) much += THEIRS;
		return much;
	}
}
