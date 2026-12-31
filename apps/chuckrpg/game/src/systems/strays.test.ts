import { Vector3 } from 'three';
import { expect, it } from 'vitest';
import { CELL, type Spot } from '../dungeon';
import type { Foe } from '../foe';
import { In } from '../game';
import { Warren } from '../warren';
import { attack } from './attack';
import { strays } from './strays';
import { DT, valley } from './valley.fixture';

const far = (a: Spot, b: Spot) => Math.hypot(a.x - b.x, a.z - b.z);

/** The way on foot from where a dungeon begins to a place `long` metres on by it, as the middles of its cells, whose end is `off` in a straight line. */
function halls(warren: Warren, long: number, off: [number, number]): Spot[] {
	const [x, z] = [Math.floor(warren.start.x / CELL), Math.floor(warren.start.z / CELL)];
	const from = new Map<string, string | null>([[`${x},${z}`, null]]);
	const mid = (k: string) => ({ x: (Number(k.split(',')[0]) + 0.5) * CELL, z: (Number(k.split(',')[1]) + 0.5) * CELL });
	for (const k of from.keys()) {
		const way: Spot[] = [];
		for (let c: string | null = k; c; c = from.get(c)!) way.unshift(mid(c));
		const gap = far(way[0], way[way.length - 1]);
		if ((way.length - 1) * CELL >= long) {
			if (gap > off[0] && gap < off[1]) return way;
			if (way.length * CELL > long + 40) continue;
		}
		const [cx, cz] = k.split(',').map(Number);
		for (const [a, b] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) if (warren.open(cx + a, cz + b) && !warren.stair(cx + a, cz + b) && !from.has(`${cx + a},${cz + b}`)) from.set(`${cx + a},${cz + b}`, k);
	}
	throw new Error('no such way');
}

/** The player at the start of a dungeon, with two beside them. */
async function delve(long = 34, seed = 3, off: [number, number] = [14, 33]) {
	const { above, allies, game, stands } = await valley(12, { x: 0, y: 0, z: 40 }, [{ x: 0, y: 0, z: 0 }, { x: 0, y: 0, z: 0 }], 0, seed);
	const { feet, warren } = game;
	const way = halls(warren, long, off);
	Object.assign(game, { outside: false, ground: warren.footing });
	const put = (foe: Foe, e: number, at: Spot) => {
		In[e] = 'dungeon';
		foe.level = warren.footing;
		foe.at.set(at.x, warren.footing.ground(at, 0.3, 1), at.z);
	};
	Object.assign(feet, { level: warren.footing, x: way[0].x, z: way[0].z });
	feet.y = warren.footing.ground(way[0], 0.3, 1);
	allies.forEach(({ e, foe }, n) => put(foe, e, { x: way[0].x + (n ? 0.5 : -0.5), z: way[0].z }));
	const [fights, catches] = [attack(game), strays(game)];
	const foes: ReturnType<typeof stands>[] = [];
	/** Puts a foe somewhere. */
	const beset = (at: Spot) => {
		const one = stands('foe');
		put(one.foe, one.e, at);
		foes.push(one);
		return one;
	};
	const frame = (to?: Spot) => {
		const gap = to ? far(to, feet) : 0;
		const go = to && gap > 0.05 ? [(to.x - feet.x) / gap, (to.z - feet.z) / gap] : [0, 0];
		if (gap > 0.05) game.me.yaw = Math.atan2(-go[0], -go[1]);
		for (const p of warren.props(feet, 1.6)) if (p.kind === 'door' && !warren.swung(p)) warren.push(p, feet);
		feet.step(DT, go[0], go[1]);
		const { camera } = game.stage;
		camera.position.set(feet.x, feet.y + 1.6, feet.z);
		camera.rotation.set(0, game.me.yaw, 0);
		camera.updateMatrixWorld();
		fights(DT, 0);
		for (const { e } of allies) catches(e, DT);
		above.within(DT, 0);
		for (const { foe } of [...allies, ...foes]) foe.update(DT, camera.position);
	};
	const runs = (each: () => void, by = way) => {
		for (const p of by) for (let k = 0; k < 90 && far(p, feet) > 0.3; k++) (frame(p), each());
		expect(far(way[way.length - 1], feet)).toBeLessThan(1);
	};
	const waits = (seconds: number, each = () => {}) => {
		for (let t = 0; t < seconds; t += DT) (frame(), each());
	};
	/** Holds those who go with the player where they are while the player runs to the end of the way. */
	const leaves = (each = () => {}, by = way) => {
		const at = allies.map(({ foe }) => foe.at.clone());
		runs(() => (allies.forEach(({ foe }, n) => foe.at.copy(at[n])), each()), by);
	};
	/** How far they are from the player, and the longest step one took since that was last asked. */
	let [were, step] = [allies.map(({ foe }) => foe.at.clone()), 0];
	const steps = () => {
		allies.forEach(({ foe }, n) => {
			step = Math.max(step, far(foe.at, were[n]));
			were[n].copy(foe.at);
		});
		return step;
	};
	const begins = () => {
		[were, step] = [allies.map(({ foe }) => foe.at.clone()), 0];
	};
	const gaps = () => allies.map(({ foe }) => far(foe.at, feet));
	return { allies, begins, beset, feet, game, gaps, leaves, put, steps, waits, warren, way };
}

const doors = (warren: Warren, way: Spot[]) => [...new Map(way.flatMap((at) => warren.props(at, CELL).filter((p) => p.kind === 'door' && far(p, at) < 0.7 * CELL)).map((p) => [p.id, p])).values()];

it.each([28, 34])('has those left %d m behind by foot come after the player by where they went', async (long) => {
	const { begins, gaps, leaves, steps, waits } = await delve(long);
	leaves();
	expect(Math.min(...gaps())).toBeGreaterThan(13);
	begins();
	waits(16, steps);
	expect(Math.max(...gaps())).toBeLessThan(6);
	expect(steps(), 'on foot').toBeLessThan(0.4);
});

it.each([['scouts', 28], ['scouts', 34], ['guards', 28], ['guards', 34]] as const)('has one who %s come too, left %d m behind', async (does, long) => {
	const { allies, begins, gaps, leaves, steps, waits } = await delve(long);
	allies[0].foe[does] = true;
	leaves();
	expect(gaps()[0]).toBeGreaterThan(13);
	begins();
	waits(16, steps);
	expect(gaps()[0]).toBeLessThan(8);
	expect(steps(), 'on foot').toBeLessThan(0.4);
});

it('has one who scouts come down a hall while the player looks at them', async () => {
	const seed = Array.from({ length: 200 }, (_, k) => k + 1).find((k) => {
		const warren = new Warren(k);
		try {
			const way = halls(warren, 16, [15.9, 22]);
			const [a, b] = [way[0], way[way.length - 1]].map(({ x, z }) => new Vector3(x, 1, z));
			return !warren.footing.struck(a, b);
		} catch {
			return false;
		}
	})!;
	expect(seed).toBeDefined();
	const { allies, begins, feet, game, gaps, leaves, steps, waits } = await delve(16, seed, [15.9, 22]);
	const { at } = allies[0].foe;
	allies[0].foe.scouts = true;
	leaves();
	expect(gaps()[0]).toBeGreaterThan(13);
	game.me.yaw = Math.atan2(feet.x - at.x, feet.z - at.z);
	begins();
	waits(10, steps);
	expect(gaps()[0]).toBeLessThan(8);
	expect(steps(), 'on foot').toBeLessThan(0.4);
});

it.each([3, 4, 5, 6])('has them come where the player first went %d cells and back', async (there) => {
	const { begins, gaps, leaves, steps, waits, way } = await delve(28);
	leaves(undefined, [...way.slice(0, there), ...way.slice(0, there - 1).reverse(), ...way]);
	begins();
	waits(16, steps);
	expect(Math.max(...gaps())).toBeLessThan(6);
	expect(steps(), 'on foot').toBeLessThan(0.4);
});

it('has them open the doors that fell shut there', async () => {
	const seed = Array.from({ length: 60 }, (_, k) => k + 1).find((k) => {
		const warren = new Warren(k);
		try {
			return doors(warren, halls(warren, 34, [20, 33]).slice(1, 4)).length > 0;
		} catch {
			return false;
		}
	})!;
	expect(seed).toBeDefined();
	const { begins, gaps, leaves, steps, waits, warren, way } = await delve(34, seed, [20, 33]);
	leaves();
	const shut = doors(warren, way.slice(1, 4));
	for (const p of shut) warren.swing(p, 0);
	begins();
	waits(16, steps);
	expect(shut.map((p) => warren.swung(p) !== 0)).not.toContain(false);
	expect(Math.max(...gaps())).toBeLessThan(6);
	expect(steps(), 'on foot').toBeLessThan(0.4);
});

it('has those who fell behind before what is known of where the player went be beside them, unseen', async () => {
	const { gaps, leaves, waits } = await delve(44);
	leaves();
	waits(8);
	expect(Math.max(...gaps())).toBeLessThan(6);
});

const LOST = [[15, 30, 8], [17, 25.2, 6], [21, 21.2, 2.8], [23, 50, 17.6], [27, 48.4, 5.6], [30, 57.2, 18]] as const;
it.each(LOST)('has one %d m off, where the player never was, be beside them soon, unseen', async (_, x, z) => {
	const { allies, game, gaps, put, waits, warren } = await delve(34, 4008210785);
	for (const { e, foe } of allies) put(foe, e, { x, z });
	const was = allies.map(({ foe }) => foe.at.clone());
	const { camera } = game.stage;
	waits(8, () => allies.forEach(({ foe }, n) => {
		const eye = was[n].clone().setY(was[n].y + 1);
		const seen = eye.clone().sub(camera.position).normalize().z < -0.4 && !warren.footing.struck(camera.position, eye);
		if (far(foe.at, was[n]) > 0.4) expect(seen).toBe(false);
		was[n].copy(foe.at);
	}));
	expect(Math.max(...gaps())).toBeLessThan(6);
});

it('leaves one alone whom the player sees', async () => {
	const { allies, begins, feet, game, put, steps, waits, warren } = await delve();
	const at = Array.from({ length: 3600 }, (_, k) => ({ x: feet.x + Math.sin(k / 573) * (9 + (k % 40) / 10), z: feet.z + Math.cos(k / 573) * (9 + (k % 40) / 10) })).find((p) => {
		const eye = feet as unknown as { x: number; y: number; z: number };
		return warren.open(Math.floor(p.x / CELL), Math.floor(p.z / CELL)) && !warren.footing.struck(new Vector3(eye.x, eye.y + 1.6, eye.z), new Vector3(p.x, 1, p.z));
	})!;
	expect(at).toBeDefined();
	game.me.yaw = Math.atan2(feet.x - at.x, feet.z - at.z);
	for (const { e, foe } of allies) put(foe, e, at);
	begins();
	waits(10, () => {
		for (const { foe } of allies) if (far(foe.at, feet) > 8) foe.at.set(at.x, foe.at.y, at.z);
		steps();
	});
	expect(steps()).toBeLessThan(0.4);
});

it('has them come after the player who is in a fight, and fight there', async () => {
	const { allies, beset, feet, game, gaps, leaves, waits } = await delve(28);
	leaves();
	const one = beset({ x: feet.x + 0.6, z: feet.z + 0.6 });
	expect(Math.min(...gaps())).toBeGreaterThan(13);
	const fought = new Set<number>();
	waits(14, () => allies.forEach(({ e }) => game.fray!.mind(e)?.on === one.e && fought.add(e)));
	expect(fought.size).toBe(2);
	expect(Math.max(...gaps())).toBeLessThan(8);
});

it('has one who is beset on the way fight there, and get within reach', async () => {
	const { allies, beset, game, gaps, leaves, waits, way } = await delve(44);
	leaves();
	const [{ e, foe }] = allies;
	const one = beset({ x: way[0].x, z: way[0].z + 1.2 });
	game.fray!.seeks(one.e);
	let [struck, on] = [Infinity, false];
	waits(6, () => {
		if (game.fray!.mind(e)?.on !== one.e) return;
		on = true;
		struck = Math.min(struck, far(foe.at, one.foe.at));
	});
	expect(on).toBe(true);
	expect(struck).toBeLessThan(1.2);
	expect(gaps()[0]).toBeGreaterThan(12);
});
