import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { GIRTH } from './foe';
import { Fray, SHOT, type Fighter, type Level, type Lure, type Player, type Prize, type Side } from './fray';
import { State } from './mind';
import { COMES, LANDS } from './swing';
import { apart, giveWay } from './systems/foes';
import { RADIUS } from './walker';

const DT = 1 / 60;

class Dummy implements Fighter {
	figure = { rotation: { y: 0 } };
	hits = 0;
	by: number | null = null;
	armed = true;
	reach = 1.1;
	blows = 3;
	stopped = 0;
	guards = false;
	raised: number | null = null;
	step = 0;
	calls = { walk: 0, raise: 0 };
	at: Vector3;
	constructor(
		readonly side: Side,
		x: number,
		z: number,
	) {
		this.at = new Vector3(x, 0, z);
	}
	walk(way: Vector3 | null, pace: number): void {
		this.calls.walk++;
		if (!way) return;
		this.at.addScaledVector(way, pace * DT);
		this.figure.rotation.y = Math.atan2(way.x, way.z);
	}
	face(to: Vector3): void {
		this.figure.rotation.y = Math.atan2(to.x - this.at.x, to.z - this.at.z);
	}
	raise(t: number | null, step = 0): void {
		this.calls.raise++;
		[this.raised, this.step] = [t, step];
	}
}

const straight = (_: object, __: number, from: { x: number; z: number }, to: { x: number; z: number }) => {
	const way = new Vector3(to.x - from.x, 0, to.z - from.z);
	return way.length() > 0.02 ? way.normalize() : null;
};

interface Blow {
	by: number;
	on: number | 'player' | null;
	step: number;
	far: number;
}

/** A fight in the open round a player at the origin. A blow counts when it comes to where it lands. */
function fight(all: Dummy[], { sees = () => true, fires, prizes, roll = () => 0.99 }: { sees?: Level['sees']; fires?: Level['fires']; prizes?: Map<number, Prize>; roll?: () => number } = {}) {
	const bodies = new Map(all.map((b, i) => [i, b] as const));
	const player: Player = { at: new Vector3(), yaw: 0, dead: false };
	const fray = new Fray((e) => bodies.get(e)?.side ?? 'foe', { sees, way: straight, fires }, roll);
	const run = (seconds: number, each?: () => void): Blow[] =>
		Array.from({ length: Math.round(seconds / DT) }, () => {
			const was = new Map([...bodies].map(([e, b]) => [e, b.raised]));
			fray.update(DT, bodies, player, prizes);
			each?.();
			return [...bodies].flatMap(([by, b]) => {
				if (b.raised === null || b.raised < LANDS || (was.get(by) ?? 0) >= LANDS) return [];
				const { on } = fray.mind(by)!;
				const to = on === 'player' ? player.at : on !== null ? (prizes?.get(on)?.near(b.at) ?? bodies.get(on)?.at) : null;
				return [{ by, on, step: b.step, far: to ? Math.hypot(to.x - b.at.x, to.z - b.at.z) : Infinity }];
			});
		}).flat();
	const on = (blows: Blow[], by: number) => [...new Set(blows.filter((b) => b.by === by).map((b) => b.on))];
	return { bodies, player, fray, run, on };
}

/** Every place that is not finite that two who go with the player are sent to or stand at, wherever `n` has them stand and turn: with a foe right along an axis from the player or not, and in a fire or not. */
function guarding(n: number, axis: boolean, burns: boolean): string[] {
	const roll = () => ((n = (n * 16807) % 2147483647) - 1) / 2147483646;
	const about = (x: number, z: number, far: number) => {
		const [round, r] = [roll() * Math.PI * 2, 0.8 + roll() * far];
		return [x + Math.sin(round) * r, z + Math.cos(round) * r] as const;
	};
	const foes = [new Dummy('foe', axis ? 0 : 0.4, 3), new Dummy('foe', ...about(0, 0, 4))];
	const allies = [new Dummy('ally', ...about(0, 3, 1.5)), new Dummy('ally', ...about(0, 0, 5))];
	const lost: string[] = [];
	const { fray, run } = fight([...allies, ...foes], { roll, fires: () => (burns ? [{ at: { x: 0.6, z: 3.6 }, out: { x: 1, z: 0 } }] : []) });
	// Not by where they walk: one who is sent to NaN asks for no way there.
	const places = fray as unknown as { place(...of: unknown[]): Vector3 };
	const place = places.place.bind(fray);
	places.place = (...of) => {
		const to = place(...of);
		if (!Number.isFinite(to.x + to.z)) lost.push(`${to.x},${to.z}`);
		return to;
	};
	const { x, z } = foes[0].at;
	run(10, () => {
		if (axis) foes[0].at.set(x, 0, z);
		for (const { at } of allies) if (!Number.isFinite(at.x + at.z)) lost.push(`at ${at.x},${at.z}`);
	});
	return lost;
}

it.each([[true, false], [false, false], [true, true]])('sends those who guard beside the player to a finite place, with a foe along an axis (%s) and a fire (%s)', (axis, burns) => {
	expect([...new Set(Array.from({ length: 60 }, (_, n) => guarding(n + 1, axis, burns)).flat())]).toEqual([]);
});

describe('one of the village', () => {
	it('fights foes and is fought by them, but has nothing against allies, and follows nobody', () => {
		const [smith, foe, ally] = [new Dummy('folk', 0, 20), new Dummy('foe', 0, 24), new Dummy('ally', 1, 19)];
		const { run, on } = fight([smith, foe, ally]);
		const blows = run(12);
		expect(on(blows, 0)).toEqual([1]);
		expect(on(blows, 2)).not.toContain(0);
		expect(on(blows, 1)).toContain(0);
		const alone = fight([new Dummy('folk', 0, 20), new Dummy('ally', 1, 2)]);
		expect(alone.run(5)).toEqual([]);
		expect(alone.bodies.get(0)!.at.z).toBe(20);
	});

	it('is gone for by a foe though they only run', () => {
		const foe = new Dummy('foe', 0, 24);
		const at = new Vector3(0, 0, 20);
		const bodies = new Map([[0, foe]]);
		const fray = new Fray((e) => (e ? 'folk' : 'foe'), { sees: () => true, way: straight }, () => 0.99);
		foe.figure.rotation.y = Math.PI;
		for (let i = 0; i < 300; i++) fray.update(DT, bodies, { at: new Vector3(0, 0, -30), yaw: 0, dead: false }, new Map([[1, { near: () => at }]]));
		expect(fray.mind(0)!.on).toBe(1);
		expect(foe.at.distanceTo(at)).toBeLessThan(2.5);
	});
});

describe('someone with a bow', () => {
	const archer = (far: number, sees = () => true) => {
		const foe = Object.assign(new Dummy('foe', 0, far), { shoots: true, shoot: () => {} });
		foe.figure.rotation.y = Math.PI;
		const bodies = new Map<number, Dummy>([[0, foe]]);
		const player: Player = { at: new Vector3(), yaw: 0, dead: false };
		const shots: number[] = [];
		let t = 0;
		const fray = new Fray(() => 'foe', { sees, way: straight, shoot: () => void shots.push(t) }, () => 0.5);
		const run = (seconds: number) => {
			const states = new Set<number>();
			for (const end = t + seconds; t < end; t += DT) {
				fray.update(DT, bodies, player);
				states.add(fray.mind(0)!.state);
			}
			return states;
		};
		return { foe, player, shots, run };
	};

	it('shoots from where it stands, one arrow at a time with a rest between', () => {
		const { foe, shots, run } = archer(6);
		run(10);
		expect(shots.length).toBeGreaterThan(2);
		expect(shots.length).toBeLessThan(5);
		for (let i = 1; i < shots.length; i++) expect(shots[i] - shots[i - 1]).toBeGreaterThan(SHOT);
		expect(foe.at.z).toBeCloseTo(6, 0);
	});

	it('looses nothing at someone who has got out of sight, and uses its fists on who is upon it', () => {
		let seen = true;
		const { foe, player, shots, run } = archer(6, () => seen);
		run(1.2);
		seen = false;
		run(3);
		expect(shots).toEqual([]);
		seen = true;
		player.at.copy(foe.at).add(new Vector3(0, 0, -1));
		const states = run(3);
		expect([states.has(State.Strike), shots.length]).toEqual([true, 0]);
	});
});

describe('an ally and what lies about', () => {
	const company = () => {
		const ally = new Dummy('ally', 1, 1);
		const bodies = new Map<number, Dummy>([[0, ally]]);
		const lures: Lure[] = [new Vector3(3, 0, 2), new Vector3(-2, 0, 3)].map((at) => ({ at, suits: () => room > 0 }));
		let room = 9;
		const took = (_: number, l: Lure) => void (room--, lures.splice(lures.indexOf(l), 1));
		const fray = new Fray((e) => bodies.get(e)!.side, { sees: () => true, way: straight, lures: () => lures, take: took }, () => 0.5);
		const player: Player = { at: new Vector3(), yaw: 0, dead: false };
		const run = (seconds: number) => Array.from({ length: Math.round(seconds / DT) }, () => (fray.update(DT, bodies, player), fray.mind(0)!.state));
		return { bodies, lures, run, full: () => (room = 0) };
	};

	it('picks up one thing after another while it is quiet', () => {
		const { lures, run } = company();
		expect(run(8)).toContain(State.Fetch);
		expect(lures).toEqual([]);
	});

	it('leaves them in a fight, and when there is no room', () => {
		const a = company();
		a.bodies.set(1, new Dummy('foe', 0, -4));
		expect(a.run(2)).not.toContain(State.Fetch);
		const b = company();
		b.full();
		expect(b.run(3)).not.toContain(State.Fetch);
	});
});

describe('an ally and a torch', () => {
	const company = () => {
		const ally: Dummy & { spare: 'torch' | 'free'; hot: number; temper(): void } = Object.assign(new Dummy('ally', 1, 1), { spare: 'free' as const, hot: 0, temper: () => void (ally.hot += DT / 2) });
		const bodies = new Map<number, Dummy>([[0, ally]]);
		const player: Player = { at: new Vector3(), yaw: 0, dead: false };
		const wall: Lure = { at: new Vector3(4, 0, 1), hangs: new Vector3(4, 1.8, 1) };
		const lures = [wall];
		const take = (): void => void ((ally.spare = 'torch'), lures.pop());
		const fray = new Fray((e) => bodies.get(e)!.side, { sees: () => true, way: straight, lures: () => lures, take }, () => 0.99);
		const run = (seconds: number) => Array.from({ length: Math.round(seconds / DT) }, () => (fray.update(DT, bodies, player), fray.mind(0)!.state));
		return { ally, bodies, player, lures, run };
	};

	it('fetches one off a wall while it is quiet, and comes back', () => {
		const { ally, player, run } = company();
		expect(run(6)).toContain(State.Fetch);
		expect(ally.spare).toBe('torch');
		expect(ally.at.distanceTo(player.at)).toBeLessThan(3.8);
	});

	it('leaves it when there is a fight, or it hangs too far from the player', () => {
		const a = company();
		a.bodies.set(1, new Dummy('foe', 0, -4));
		expect(a.run(2)).not.toContain(State.Fetch);
		const b = company();
		b.lures[0].at.x = 7;
		expect(b.run(2)).not.toContain(State.Fetch);
	});

	it('heats its sword before it goes at someone far off, but not at someone near', () => {
		for (const [z, heats] of [[-7, true], [-2, false]] as const) {
			const { ally, bodies, run } = company();
			ally.spare = 'torch';
			const foe = new Dummy('foe', 0, z);
			foe.armed = false;
			foe.walk = () => {};
			bodies.set(1, foe);
			const states = run(6);
			expect(states.includes(State.Temper)).toBe(heats);
			expect(states).toContain(State.Strike);
			if (heats) expect(states.indexOf(State.Strike)).toBeGreaterThan(states.lastIndexOf(State.Temper));
			expect(ally.hot > 0.9).toBe(heats);
		}
	});
});

describe('a foe', () => {
	it('notices, walks up and strikes, again and again, from where its blows land', () => {
		const foe = new Dummy('foe', 0, -5);
		const { run } = fight([foe]);
		expect(run(0.5)).toEqual([]);
		expect(foe.at.z).toBe(-5);
		const blows = run(14);
		expect(blows.length).toBeGreaterThan(5);
		for (const b of blows) expect(Math.abs(b.far - foe.reach)).toBeLessThan(0.15);
	});

	it('does not notice someone behind it, out of sight or far off, until it is hit', () => {
		for (const [far, sees, turn] of [[5, true, Math.PI], [5, false, 0], [12, true, 0]] as const) {
			const foe = new Dummy('foe', 0, -far);
			foe.figure.rotation.y = turn;
			const { run } = fight([foe], { sees: () => sees });
			run(3);
			expect(foe.at.z).toBe(-far);
			foe.hits++;
			run(2);
			expect(foe.at.length()).toBeLessThan(far);
		}
	});

	it('goes from one blow into the next, each wound up quicker than the first', () => {
		const foe = new Dummy('foe', 0, -1.1);
		const { run } = fight([foe]);
		const blows = run(6);
		expect(blows.slice(0, 4).map((b) => b.step)).toEqual([0, 1, 2, 0]);
		const one = fight([new Dummy('foe', 0, -1.1)], { roll: () => 0 });
		expect(one.run(6).every((b) => b.step === 0)).toBe(true);
	});

	it('does not go on with its blows at someone who has stepped away', () => {
		const foe = new Dummy('foe', 0, -1.1);
		const { run, player } = fight([foe]);
		while (foe.raised === null || foe.raised < COMES) run(DT);
		player.at.z = 3;
		expect(run(0.8).map((b) => b.step)).toEqual([0]);
	});

	it('is put off its blow by one it takes, though not by every one from its own kind', () => {
		const foe = new Dummy('foe', 0, -1.1);
		const { run, fray } = fight([foe, new Dummy('ally', 40, 0)]);
		const windup = () => {
			while (foe.raised === null || foe.raised < 0.3) run(DT);
		};
		windup();
		foe.hits++;
		run(DT);
		expect([foe.raised, fray.mind(0)!.state]).toEqual([null, State.Reel]);
		run(1.5);
		windup();
		[foe.hits, foe.by] = [foe.hits + 1, 1];
		run(DT);
		expect(foe.raised).toBeNull();
		run(0.5);
		[foe.hits, foe.by] = [foe.hits + 1, 1];
		run(DT);
		expect(fray.mind(0)!.state).not.toBe(State.Reel);
	});

	it('that stands firm is put off by nobody for a while, and stays after the player it seeks', () => {
		const [lord, other] = [new Dummy('foe', 0, 5), new Dummy('ally', 0, 6)] as (Dummy & { poise?: number })[];
		lord.poise = 4;
		const { fray, run } = fight([lord, other]);
		run(0.5);
		fray.seeks(0);
		let reeled = 0;
		run(3.5, () => {
			[lord.by, lord.hits] = [1, lord.hits + 1];
			reeled += Number(fray.mind(0)!.state === State.Reel);
			expect(fray.mind(0)!.on).toBe('player');
		});
		expect(reeled).toBe(0);
		run(1, () => {
			lord.hits++;
			reeled += Number(fray.mind(0)!.state === State.Reel);
		});
		expect(reeled).toBeGreaterThan(0);
	});

	it('can be backed away from once its blow is under way, by the player', () => {
		const foe = new Dummy('foe', 0, -1.1);
		const { run, player } = fight([foe]);
		while (foe.raised === null || foe.raised < 0.4) run(DT);
		const [blow] = run(0.5, () => void (player.at.z += 2.6 * DT));
		expect(blow.far).toBeGreaterThan(foe.reach + 0.5);
	});

	it('is put off by having its blow turned aside', () => {
		const foe = new Dummy('foe', 0, -1.1);
		const { run, fray } = fight([foe]);
		while (foe.raised === null || foe.raised < LANDS) run(DT);
		fray.turn(0);
		expect(run(0.5)).toEqual([]);
		expect(foe.raised).toBeNull();
	});

	it('does not strike without its arm, nor the dead', () => {
		const maimed = new Dummy('foe', 0, -3);
		maimed.armed = false;
		expect(fight([maimed]).run(8)).toEqual([]);
		const { run, player } = fight([new Dummy('foe', 0, -1)]);
		player.dead = true;
		expect(run(8)).toEqual([]);
	});
});

describe('the fray', () => {
	it('sets foes on the player when they are nearest, and allies on foes', () => {
		const { run, on } = fight([new Dummy('foe', 0, -4), new Dummy('ally', 0, 2), new Dummy('foe', 0, 7)]);
		const blows = run(8);
		expect(on(blows, 0)).toEqual(['player']);
		expect(on(blows, 1)).toEqual([2]);
		expect(on(blows, 2)).toEqual([1]);
	});

	it('lets an ally who steps in draw them off the player, and leaves the player the nearest', () => {
		const { run, on } = fight([new Dummy('foe', 0, -4), new Dummy('foe', 1, -5), new Dummy('ally', 1, 1)]);
		const blows = run(8);
		expect(on(blows, 2)).toEqual([1]);
		expect(on(blows, 1)).toEqual([2]);
	});

	it('turns a foe on whoever struck it, the player too', () => {
		const foe = new Dummy('foe', 0, -5);
		const { player, run, on } = fight([foe, new Dummy('ally', 0, -6)]);
		player.at.set(0, 0, -3);
		expect(on(run(3), 0)).toEqual([1]);
		[foe.hits, foe.by] = [foe.hits + 1, null];
		expect(on(run(4), 0)).toEqual(['player']);
	});

	it('lets two at a time strike at one body, and keeps the rest standing off it', () => {
		const all = [0, 1, 2, 3, 4].map((i) => new Dummy('foe', i - 2, -4));
		const { run, on, fray } = fight(all);
		run(5);
		let most = 0;
		const off: number[] = [];
		const blows = run(20, () => {
			most = Math.max(most, all.filter((_, e) => fray.mind(e)!.state === State.Strike).length);
			for (const [e, b] of all.entries()) if (fray.mind(e)!.state === State.Guard) off.push(b.at.length());
		});
		expect(most).toBe(2);
		expect(off.reduce((a, b) => a + b, 0) / off.length).toBeGreaterThan(1.6);
		expect(all.filter((_, e) => on(blows, e).length).length).toBeGreaterThanOrEqual(4);
	});

	it('keeps those on one side apart while they fight', () => {
		for (const side of ['foe', 'ally'] as const) {
			const many = [0, 1, 2].map((i) => new Dummy(side, i * 0.1, side === 'foe' ? -4 : 1));
			const { run } = fight(side === 'foe' ? many : [...many, new Dummy('foe', 0, -5)]);
			const part = () => apart(many.map((b) => b.at));
			run(5, part);
			const gaps: number[] = [];
			run(10, () => (part(), many.forEach((a, i) => many.slice(i + 1).forEach((b) => gaps.push(a.at.distanceTo(b.at))))));
			expect(gaps.filter((g) => g < 2 * GIRTH - 0.02).length / gaps.length, side).toBeLessThan(0.01);
			expect(gaps.reduce((a, b) => a + b, 0) / gaps.length, side).toBeGreaterThan(1.3);
		}
	});

	it('has allies give way to the player, never standing in them', () => {
		const me = new Vector3();
		const [in_, near, far] = [new Vector3(0.1, 0, 0), new Vector3(0, 0, 0.6), new Vector3(2, 0, 0)];
		giveWay([in_, near, far], me, 1 / 60);
		expect(in_.length()).toBeGreaterThanOrEqual(RADIUS + GIRTH - 1e-9);
		expect(near.length()).toBeGreaterThan(0.6);
		expect(far.x).toBe(2);
		for (let i = 0; i < 120; i++) giveWay([near], me, 1 / 60);
		expect(near.length()).toBeGreaterThan(0.85);
	});

	it('has an ally follow and stop by the player, and come back from too far', () => {
		const ally = new Dummy('ally', 0, -8);
		const { bodies, player, run } = fight([ally]);
		run(8);
		expect(ally.at.length()).toBeGreaterThan(2);
		expect(ally.at.length()).toBeLessThan(4);
		const stood = ally.at.clone();
		run(2);
		expect(ally.at.distanceTo(stood)).toBe(0);
		bodies.set(1, new Dummy('foe', 0, -14));
		player.at.set(0, 0, 11);
		run(1);
		expect(ally.at.z).toBeGreaterThan(stood.z);
	});

	it('brings an ally to the player when there is no way to its own place', () => {
		const ally = new Dummy('ally', 0, -8);
		const player: Player = { at: new Vector3(), yaw: 0, dead: false };
		const way: Level['way'] = (who, dt, from, to) => (to === player.at ? straight(who, dt, from, to) : null);
		const fray = new Fray(() => 'ally', { sees: () => true, way });
		for (let i = 0; i < 8 / DT; i++) fray.update(DT, new Map([[0, ally]]), player);
		expect(ally.at.length()).toBeLessThan(4);
	});

	it('has an ally keep pace with a player who walks, and stop only when they do', () => {
		const [a, b] = [new Dummy('ally', -1.35, 1.05), new Dummy('ally', 1.35, 1.05)];
		const { player, run } = fight([a, b]);
		const paces: number[] = [];
		const last = a.at.clone();
		const step = (pace: number) => () => {
			player.at.z -= pace * DT;
			paces.push(a.at.distanceTo(last) / DT);
			last.copy(a.at);
		};
		run(2, step(3.2));
		paces.length = 0;
		run(6, step(3.2));
		expect(Math.min(...paces)).toBeGreaterThan(2.9);
		expect(Math.max(...paces)).toBeLessThan(3.5);
		expect(a.at.distanceTo(player.at)).toBeLessThan(4);
		run(3, step(0));
		paces.length = 0;
		run(2, step(0));
		expect(Math.max(...paces)).toBe(0);
	});

	it('has allies let a player who turns back through, and step off one who comes to stand by them', () => {
		const pair = [new Dummy('ally', -1.6, 1.9), new Dummy('ally', 1.6, 1.9)];
		const { player, run } = fight(pair);
		let near = Infinity;
		const step = (pace: number) => () => {
			player.at.z += pace * DT;
			near = Math.min(near, ...pair.map((a) => a.at.distanceTo(player.at)));
		};
		run(2, step(-3.2));
		player.yaw = Math.PI;
		run(4, step(3.2));
		expect(near).toBeGreaterThan(1.3);
		for (const a of pair) expect(player.at.z - a.at.z).toBeGreaterThan(1.2);
		run(2, step(0));
		player.at.copy(pair[0].at).x += 0.5;
		run(3);
		for (const a of pair) expect(a.at.distanceTo(player.at)).toBeGreaterThan(1.6);
	});

	it('has an ally stand off a player whose back is to a wall', () => {
		const ally = new Dummy('ally', 0.3, -0.5);
		const player: Player = { at: new Vector3(), yaw: 0, dead: false };
		// All behind them is wall.
		const way: Level['way'] = (who, dt, from, to) => straight(who, dt, from, { x: to.x, z: Math.min(0, to.z) });
		const fray = new Fray(() => 'ally', { sees: () => true, way, free: (_, p) => p.z < 0.1 });
		for (let i = 0; i < 5 / DT; i++) fray.update(DT, new Map([[0, ally]]), player);
		expect(ally.at.distanceTo(player.at)).toBeGreaterThan(1.9);
	});

	it('gives allies who follow a place each', () => {
		const [a, b] = [new Dummy('ally', 0, -8), new Dummy('ally', 0.1, -8)];
		const { run } = fight([a, b]);
		run(8);
		expect(a.at.distanceTo(b.at)).toBeGreaterThan(1.8);
	});

	it('has allies take a foe each, and leave the player theirs', () => {
		const { run, on } = fight([new Dummy('foe', 0, -2), new Dummy('foe', 3, -5), new Dummy('foe', -3, -5), new Dummy('ally', 1, 1), new Dummy('ally', -1, 1)]);
		const blows = run(6);
		expect([...on(blows, 3), ...on(blows, 4)].sort()).toEqual([1, 2]);
	});

	it('has two allies on one foe come in from either side of it, not in front of the player', () => {
		const [a, b] = [new Dummy('ally', 0.5, 1), new Dummy('ally', -0.5, 1)];
		const foe = new Dummy('foe', 0, -4);
		const { run } = fight([foe, a, b]);
		let hidden = 0;
		run(20, () => {
			const [x, z] = [foe.at.x / foe.at.length(), foe.at.z / foe.at.length()];
			for (const { at } of [a, b]) if (at.length() < foe.at.length() && Math.abs(at.x * z - at.z * x) < GIRTH) hidden++;
		});
		expect(a.at.distanceTo(b.at)).toBeGreaterThan(1);
		expect(hidden / (2 * 20 * 60)).toBeLessThan(0.05);
	});

	it('sets allies on a beast at its near side, and has them out of its way', () => {
		const ally = new Dummy('ally', 0, 0);
		let danger: Vector3 | null = null;
		const beast = { near: () => new Vector3(0, 0, 4), danger: () => danger };
		const { run, player, fray } = fight([ally], { prizes: new Map([[7, beast]]) });
		player.at.set(0, 0, -2);
		expect(new Set(run(6).map((b) => `${b.by} ${b.on}`))).toEqual(new Set(['0 7']));
		expect(ally.at.z).toBeGreaterThan(2.5);
		danger = new Vector3(1, 0, 0);
		const { x } = ally.at;
		run(0.8);
		expect(fray.mind(0)!.state).toBe(State.Dodge);
		expect(ally.at.x).toBeGreaterThan(x + 1);
	});

	it('leaves the dead and the fallen alone, and nobody fights through a wall', () => {
		const fell = fight([new Dummy('foe', 0, -8), new Dummy('ally', 0, -7)]);
		expect(fell.run(4).length).toBeGreaterThan(0);
		fell.bodies.delete(0);
		fell.run(0.5);
		expect(fell.run(4)).toEqual([]);
		expect(fight([new Dummy('foe', 0, -1), new Dummy('ally', 1, 0)], { sees: () => false }).run(5)).toEqual([]);
	});

	it('gives whoever takes the number of one who is gone a mind of their own', () => {
		const { bodies, run, on } = fight([new Dummy('foe', 0, -4)]);
		run(1);
		const other = new Dummy('foe', 0, -3);
		bodies.set(0, other);
		expect(on(run(5), 0)).toEqual(['player']);
		expect(other.at.z).toBeGreaterThan(-2.5);
	});

	it('asks each body once a frame to walk and to raise its arm', () => {
		const all = [new Dummy('foe', 0, -4), new Dummy('ally', 1, 1), new Dummy('foe', 30, 0)];
		fight(all).run(10);
		for (const { calls } of all) expect(calls).toEqual({ walk: 600, raise: 600 });
	});
});

describe('one who guards the player', () => {
	const guard = (x: number, z: number) => Object.assign(new Dummy('ally', x, z), { guards: true });

	it('has a foe come for it and not for a player who is nearer, until the player strikes that foe', () => {
		const foe = new Dummy('foe', 0, -4);
		const { run, on } = fight([foe, guard(2, 1)]);
		expect(on(run(5), 0)).toEqual([1]);
		[foe.hits, foe.by] = [foe.hits + 1, null];
		expect(on(run(3), 0)).toEqual(['player']);
		expect(on(run(8), 0)).toContain(1);
	});

	it('goes for whoever is on the player before one who is nearer', () => {
		const { fray, run } = fight([new Dummy('foe', 0, -1.2), new Dummy('foe', 6.2, 1), guard(3, 1)], { sees: (a) => a.x < 5 });
		run(1);
		expect(fray.mind(2)!.on).toBe(0);
	});

	it('goes ahead of a player who walks, out of their way, and the others behind', () => {
		const [front, back] = [guard(2, 2), new Dummy('ally', -2, 2)];
		const { player, run } = fight([front, back]);
		let near = Infinity;
		run(6, () => {
			player.at.z -= 3.2 * DT;
			near = Math.min(near, front.at.distanceTo(player.at));
		});
		expect(front.at.z).toBeLessThan(player.at.z - 0.8);
		expect(Math.abs(front.at.x)).toBeGreaterThan(1.8);
		expect(back.at.z).toBeGreaterThan(player.at.z + 1);
		expect(near).toBeGreaterThan(1.3);
	});

	it('goes behind where it is too narrow to be ahead and out of the way', () => {
		const front = guard(0.3, 3);
		const player: Player = { at: new Vector3(), yaw: 0, dead: false };
		const fray = new Fray(() => 'ally', { sees: () => true, way: straight, free: (_, p) => Math.abs(p.x) < 1 });
		for (let i = 0; i < 5 / DT; i++) {
			player.at.z -= 3.2 * DT;
			fray.update(DT, new Map([[0, front]]), player);
		}
		expect(front.at.z).toBeGreaterThan(player.at.z + 1);
	});
});

describe('a raid', () => {
	const alone = (raider: Dummy, level: Partial<Level>) => {
		const fray = new Fray((e) => (e === 0 ? 'foe' : 'folk'), { sees: () => true, way: straight, ...level }, () => 0.99);
		const player: Player = { at: new Vector3(), yaw: 0, dead: false };
		return { fray, run: (seconds: number) => { for (let t = 0; t < seconds; t += DT) fray.update(DT, new Map([[0, raider]]), player); } };
	};

	it('goes on past a player it has not noticed, where no ways are known too', () => {
		const raider = new Dummy('foe', 10, 0);
		const { run } = alone(raider, { way: () => null, bound: () => ({ x: 10, z: 30 }) });
		run(5);
		expect(raider.at.z).toBeGreaterThan(8);
		expect(raider.at.x).toBeCloseTo(10);
	});

	it('does not lay to the player a blow that another page told of', () => {
		const raider = new Dummy('foe', 0, 20);
		const { fray, run } = alone(raider, {});
		[raider.hits, raider.by] = [0, -1];
		run(0.1);
		raider.hits++;
		run(0.1);
		const told = raider.at.clone();
		expect(told.z).toBeCloseTo(20, 1);
		raider.by = null;
		raider.hits++;
		run(2);
		expect([fray.mind(0)!.on, raider.at.z < 19]).toEqual(['player', true]);
	});
});

describe('an ally who is called', () => {
	it('leaves a fight to come to the player, and goes on with it after', () => {
		const [ally, foe] = [new Dummy('ally', 0, 7), new Dummy('foe', 0, 8.2)];
		const { fray, run } = fight([ally, foe]);
		run(1);
		expect(fray.mind(0)!.on).toBe(1);
		fray.summon(0);
		let near = Infinity;
		run(3, () => (near = Math.min(near, ally.at.length())));
		expect(near).toBeLessThan(4);
		run(6);
		expect(fray.mind(0)!.on).toBe(1);
	});

	it('goes where they leave to, whoever is about', () => {
		const [ally, foe] = [new Dummy('ally', 0, 3), new Dummy('foe', 0, 4.5)];
		const { fray, run } = fight([ally, foe]);
		fray.leaves.set(0, { x: 14, z: 3 });
		run(5);
		expect(ally.at.x).toBeGreaterThan(12);
	});
});
