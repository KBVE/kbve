/** How the horse of one who comes along keeps beside and behind the player's: straight there, round what is between, or along it until the way round is known. */
import type { Vector3 } from 'three';
import { GIRTH, PACE, SULKS, ahead, clear, seekPath, unhoused, type Horse } from './horse';
import { GATHERS, type Reins, type Ride } from './ride';
import { Round } from './search';
import { STEEPEST, fastest, tread } from './slope';
import { built, footing } from './valley';

interface Spot {
	x: number;
	z: number;
}

/** Where it goes: behind the player's horse and to one side of it, in metres, and how far ahead, in seconds, it aims for where that will be. */
const BEHIND = 3.2;
const BESIDE = 1.8;
const LEADS = 0.8;
/** How often it looks again for its way round, in seconds. */
const LOOKS = 1;
/** How much room its place has to have about it for a way there to be found, in metres. */
const ROOM = 1.9;
/** How far it tries a way along what bars it, and how much of that it has to get on, in metres, how far it turns aside for it, in radians, and how long it keeps to it, in seconds. */
const TRIES = 3;
const GETS = 1.5;
const TURNS = [0, 0.4, 0.8, 1.2, 1.6, 2, 2.4];
const KEEPS = 0.8;
/** The ways it tries to stay along it, from toward it to away and back, in radians. */
const BENDS = [-1.6, -1.2, -0.8, -0.4, 0, 0.4, 0.8, 1.2, 1.6, 2, 2.4, 2.8, 3.2];
/** How much nearer it has to be than where it began to go along something before it tries straight on again, and how far its goal may have gone meanwhile, in metres. */
const NEARER = 1;
const STRAYS = 3;
/** How much farther off than where it began it may come along one side, and how far it goes along it in all, in metres. */
const FARTHER = 10;
const LONG = 40;

/** Where it comes to that goes `far` from `at` toward `yaw`, kept off walls and ground too steep for it. */
function gets(at: Spot, yaw: number, far: number): Spot {
	const to = { x: at.x, z: at.z };
	for (let gone = 0; gone < far && tread(to, yaw, 0.5); gone += 0.5) {
		footing.collide(to as Vector3, GIRTH);
		unhoused(to, GIRTH);
	}
	return to;
}

/** How far it was from where it wanted to when it began to go along something. */
interface Begun {
	from: number;
	to: Spot;
}
/** Which way it goes along it, to which side of the straight way, for how long still, how far it has gone and may come from its goal, and whether this is the other side. */
interface Along extends Spot, Begun {
	side: number;
	keeps: number;
	gone: number;
	most: number;
	other: boolean;
	was: Spot;
}

const apart = (a: Spot, b: Spot) => Math.hypot(a.x - b.x, a.z - b.z);
/** Whether it is still no nearer the same goal. */
const stays = (had: Begun, at: Spot, to: Spot) => apart(at, to) > had.from - NEARER && apart(to, had.to) < STRAYS;

/** The first of the ways `yaws` from `at` by which it gets on; null when there is none. */
function first(at: Spot, yaws: readonly number[]): Spot | null {
	for (const yaw of yaws) {
		const by = gets(at, yaw, TRIES);
		const far = Math.hypot(by.x - at.x, by.z - at.z);
		if (far > GETS) return { x: (by.x - at.x) / far, z: (by.z - at.z) / far };
	}
	return null;
}

/** Which way it gets on from `at` that leads most nearly to `to`, or with `had` on along the same side until it is nearer than where that began; null when it is shut in. */
function skirts(at: Spot, to: Spot, had: Along | null): Along | null {
	if (had && stays(had, at, to)) {
		const yaw = Math.atan2(had.x, had.z);
		const way = first(at, BENDS.map((turn) => yaw + turn * had.side));
		return way && { ...had, ...way, keeps: KEEPS };
	}
	const want = Math.atan2(to.x - at.x, to.z - at.z);
	const side = had && had.x * Math.cos(want) - had.z * Math.sin(want) < 0 ? -1 : 1;
	const way = first(at, TURNS.flatMap((turn) => [want + turn * side, want - turn * side]));
	if (!way) return null;
	const across = way.x * Math.cos(want) - way.z * Math.sin(want);
	const from = apart(at, to);
	return { ...way, side: Math.abs(across) < 0.1 ? side : Math.sign(across), keeps: KEEPS, from, to: { x: to.x, z: to.z }, gone: 0, most: from + FARTHER, other: false, was: { x: at.x, z: at.z } };
}

/** How near its place it stays where it is, in metres, when the player stands and no straight way leads on. */
const SETTLES = 4;

export class Chase {
	readonly round = new Round((from, to) => seekPath(from, to, STEEPEST), LOOKS);
	private along: Along | null = null;
	/** Where neither side led: it goes no way but straight at it. */
	private vain: Begun | null = null;

	/** Where it is to be beside the player's horse `lead`, ridden as `by`. */
	place(h: Horse, lead: Horse, by: Ride): Spot {
		const side = (h.own ?? 1) % 2 ? -1 : 1;
		const [fx, fz] = [Math.sin(lead.yaw), Math.cos(lead.yaw)];
		// Where the player's horse will be in a moment, so as not to fall behind it and turn back.
		const soon = by.speed * LEADS;
		const to = { x: lead.x + fx * (soon - BEHIND) + fz * side * BESIDE, z: lead.z + fz * (soon - BEHIND) - fx * side * BESIDE };
		built(to, ROOM);
		unhoused(to, ROOM);
		return to;
	}

	private heads(h: Horse, to: Spot, dt: number): Spot {
		const { round } = this;
		if (clear(h, to, STEEPEST)) {
			round.drop();
			this.along = this.vain = null;
			return to;
		}
		round.look(h, to, dt);
		const goal = round.way?.length ? ahead(h, round.way, STEEPEST) : to;
		if (goal !== to && clear(h, goal, STEEPEST)) {
			this.along = this.vain = null;
			return goal;
		}
		return this.aside(h, goal, dt);
	}

	/** Along what it stands by, as `clear` finds nowhere to go so near a wall. */
	private aside(h: Horse, to: Spot, dt: number): Spot {
		if (this.vain && stays(this.vain, h, to)) return to;
		this.vain = null;
		const { along } = this;
		if (along && stays(along, h, to)) {
			along.gone += apart(h, along.was);
			along.was = { x: h.x, z: h.z };
			const far = apart(h, to);
			if (along.gone > LONG || far > along.most) {
				if (along.other) {
					[this.vain, this.along] = [{ from: along.from, to: along.to }, null];
					return to;
				}
				// Back the way it came, and past where it began.
				Object.assign(along, { x: -along.x, z: -along.z, side: -along.side, gone: -along.gone, most: Math.max(along.most, far + NEARER), other: true, keeps: 0 });
			}
		}
		const goes = () => {
			const by = gets(h, Math.atan2(along!.x, along!.z), 1);
			return apart(by, h) > 0.5;
		};
		if (!along || (along.keeps -= dt) <= 0 || !goes()) this.along = skirts(h, to, along);
		return this.along ? { x: h.x + this.along.x * TRIES, z: h.z + this.along.z * TRIES } : to;
	}

	/** What its rider asks of it for a frame. It keeps the player's pace: a gallop when they gallop, a walk when they walk, and quicker to catch up. */
	reins(h: Horse, r: Ride, lead: Horse, by: Ride, dt: number): Reins {
		const to = this.place(h, lead, by);
		const far = Math.hypot(to.x - h.x, to.z - h.z);
		const goal = this.heads(h, to, dt);
		const want = Math.atan2(goal.x - h.x, goal.z - h.z);
		const off = Math.atan2(Math.sin(want - r.yaw), Math.cos(want - r.yaw));
		const pace = Math.abs(by.speed);
		const near = goal !== to && pace < 0.3 ? SETTLES : 0;
		r.walks = far < 5 && pace <= PACE.Walk + 0.1;
		return {
			ahead: far > (near || 1.2) && Math.abs(off) < 2 ? 1 : 0, spurs: (pace > PACE.Canter || far > 9) && (h.content ?? 1) >= SULKS, looks: r.yaw,
			steer: far > (near || 0.6) ? Math.max(-1, Math.min(1, -off * 2)) : 0,
			most: Math.min(fastest(h, r.yaw), pace + Math.sqrt(2 * GATHERS * far)),
		};
	}
}
