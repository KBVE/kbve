import type { Vector3 } from 'three';
import { expect, it, vi } from 'vitest';
import { DOORS } from '../doorways';
import type { Foe } from '../foe';
import { footing } from '../valley';
import { RADIUS } from '../walker';
import { DT, valley, type At } from './valley.fixture';

const on = (x: number, z: number): At => ({ x, y: footing.ground({ x, z } as never, 0, 1000), z });
/** Somewhere on the floor under a height, out of what is solid. */
const within = ({ x, z }: { x: number; z: number }, from: number): At => {
	const at = { x, y: footing.ground({ x, z } as never, RADIUS, from), z };
	footing.collide(at as never, RADIUS, at.y);
	return at;
};
const far = (a: { x: number; z: number }, b: { x: number; z: number }) => Math.hypot(a.x - b.x, a.z - b.z);
/** Ground that can be walked over for 40 m, far from any house. */
const field = (() => {
	for (let x = -60; x <= 60; x += 4)
		for (let z = -40; z <= 160; z += 4) {
			const line = Array.from({ length: 80 }, (_, k) => on(x, z + k / 2));
			const clear = (p: At) => {
				const at = { ...p };
				footing.collide(at as never, RADIUS + 0.5, p.y);
				return far(at, p) < 1e-3;
			};
			if (line.every((p, k) => clear(p) && (!k || Math.abs(p.y - line[k - 1].y) < 0.15))) return line;
		}
	throw new Error('no field');
})();
const [me, foes, near, away] = [field[4], [field[6], field[8]], field[7], [field[64], field[68]]];

/** The player among foes who are held where they are, and those who go with them at some places. */
async function fight(own: At[], beset = foes) {
	const { allies, game, run, stands } = await valley(12, me, own);
	const all = beset.map((at) => {
		const { e, foe } = stands('foe');
		foe.at.copy(at as never);
		return { e, foe, at };
	});
	const mind = (e: number) => game.fray?.mind(e)?.on ?? null;
	const steps = allies.map(({ foe }) => foe.at.clone());
	const held = (each = () => {}) => () => {
		for (const { e, foe, at } of all) (foe.at.copy(at as never), game.fray!.seeks(e));
		allies.forEach(({ foe }, n) => {
			expect(steps[n].distanceTo(foe.at), 'nobody is set anywhere').toBeLessThan(0.6);
			steps[n].copy(foe.at);
		});
		each();
	};
	return { all, allies, game, mind, run: (seconds: number, each?: () => void) => run(seconds, undefined, held(each)) };
}
const walks = (foe: Foe, was: Vector3, seconds: number) => foe.at.distanceTo(was) / seconds;

it('has companions who are far off run to a player among foes, and fight beside them', async () => {
	const { all, allies, game, mind, run } = await fight(away);
	run(1);
	const were = allies.map(({ foe }) => foe.at.clone());
	run(3, () => expect(game.fray!.calm).toBe(false));
	for (const [n, { foe }] of allies.entries()) expect(walks(foe, were[n], 3), 'at a run').toBeGreaterThan(4.3);
	const fought = new Set<number>();
	run(9, () => allies.forEach(({ e }) => all.some((f) => f.e === mind(e)) && fought.add(e)));
	expect(fought).toEqual(new Set(allies.map(({ e }) => e)));
	for (const { foe } of allies) expect(far(foe.at, me)).toBeLessThan(6);
});

it('leaves those who fight near the player to it', async () => {
	const { all, allies, mind, run } = await fight([near, away[0]]);
	run(2);
	const [first] = allies;
	run(6, () => {
		expect(all.map((f) => f.e)).toContain(mind(first.e));
		expect(far(first.foe.at, foes[0])).toBeLessThan(5);
	});
});

it('leaves a scout to the foe they fight ahead of the player', async () => {
	const { all, allies, mind, run } = await fight([field[30]], [...foes, field[33]]);
	const [scout] = allies;
	scout.foe.scouts = true;
	run(1.5);
	expect(mind(scout.e)).toBe(all[2].e);
	run(4, () => expect(far(scout.foe.at, me)).toBeGreaterThan(12));
	expect(mind(scout.e)).toBe(all[2].e);
});

it('leaves those who are near enough to the fray, which leads them round a fire', async () => {
	const luck = vi.spyOn(Math, 'random').mockReturnValue(0.5);
	const { allies, game, run } = await fight([field[26]]);
	const fire = field[23];
	const from = allies[0].foe.at.clone();
	run(2, () => allies[0].foe.at.copy(from));
	expect(game.fray!.calm).toBe(false);
	game.blazes.push({ at: fire, out: { x: 1, z: 0 } } as never);
	let nearest = Infinity;
	run(4, () => (nearest = Math.min(nearest, far(allies[0].foe.at, fire))));
	luck.mockRestore();
	expect(far(allies[0].foe.at, me)).toBeLessThan(8);
	expect(nearest).toBeGreaterThan(0.6);
});

it.each([[33, 0], [32, 17]])('has one who goes in next door on the way to a player in a fight, behind door %d, come out again and on', async (door, k) => {
	const l = DOORS[door];
	const by = (out: number, aside: number) => within({ x: l.way.x + l.nx * out + l.nz * aside, z: l.way.z + l.nz * out - l.nx * aside }, l.y + 0.3);
	const round = (k / 24) * Math.PI * 2;
	const [player, foe] = [by(-2.5, 0), by(-3.3, 0.6)];
	const { allies, game, run, stands } = await valley(12, player, [within({ x: player.x + Math.sin(round) * 18, z: player.z + Math.cos(round) * 18 }, 1000)]);
	const one = stands('foe');
	run(20, undefined, () => {
		one.foe.at.copy(foe as never);
		game.fray!.seeks(one.e);
	});
	expect(far(allies[0].foe.at, player)).toBeLessThan(6);
});

it('has whoever leaves for good go on with that', async () => {
	const { allies, game, run } = await fight([away[0]]);
	const to = field[79];
	run(2);
	expect(game.fray!.calm).toBe(false);
	game.fray!.leaves.set(allies[0].e, to);
	run(0.5);
	const was = far(allies[0].foe.at, me);
	run(3);
	expect(far(allies[0].foe.at, me)).toBeGreaterThan(was - 0.1);
});

it('has them come at an easier pace when there is no fight', async () => {
	const { allies, run } = await fight([away[0]], []);
	run(1);
	const was = allies[0].foe.at.clone();
	run(3);
	expect(walks(allies[0].foe, was, 3)).toBeLessThan(4.2);
});
