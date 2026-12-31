import { BLOCK, CELL, MODULES, type Spot } from './dungeon';
import { before, type Fixture, out, route, WINCH } from './fixture';
import { AROUND } from './modules';
import { type Block, PROPS } from './props';
import { gallery } from './quarters';

/** One dead end with a chest in how many is left as it is. */
const BARE = 3;
/** One gate in how many is raised by a winch and not a lever. */
const WOUND = 3;
/** How far from its gate what raises it may be, on the plan, in metres. */
const NEAR = 9.5;
/** How much wall is kept clear on either side of a lever's middle, and of a winch's. */
const CLEAR = { lever: 0.8, winch: WINCH.w / 2 + 0.75 };

/**
 * Bars a dead end with a chest in it, and has a lever or a winch raise the bars from the passage it leads off.
 * Nothing else is ever behind them, so nobody is kept from the way on. `free` says which cells may have anything built into them.
 */
export function bar(roll: (n: number) => number, bx: number, bz: number, made: Block, free: (x: number, z: number) => boolean): void {
	const [x0, z0] = [bx * BLOCK, bz * BLOCK];
	const open = (x: number, z: number) => x >= 0 && z >= 0 && x < BLOCK && z < BLOCK && made.open[z * BLOCK + x] === 1;
	const cell = (p: Spot) => [Math.floor(p.x / CELL) - x0, Math.floor(p.z / CELL) - z0] as const;
	const middle = (x: number, z: number): Spot => ({ x: (x0 + x + 0.5) * CELL, z: (z0 + z + 0.5) * CELL });
	const far = (a: Spot, b: Spot) => Math.hypot(a.x - b.x, a.z - b.z);
	const holds = (x: number, z: number) => (p: Spot) => cell(p)[0] === x && cell(p)[1] === z;
	const built = [...made.props, ...(made.fixtures ?? [])];
	const plain = (x: number, z: number) => open(x, z) && !made.tall[z * BLOCK + x] && free(x, z);

	const ends = Array.from({ length: MODULES * MODULES }, (_, m) => [(m % MODULES) * 2 + 1, Math.floor(m / MODULES) * 2 + 1]).flatMap(([x, z]) => {
		const ways = AROUND.flatMap(([dx, dz], s) => (open(x + dx, z + dz) ? [s] : []));
		const chest = made.props.find((p) => p.kind === 'chest' && !p.rich && holds(x, z)(p));
		if (!chest || ways.length !== 1 || !plain(x, z)) return [];
		const [s] = ways;
		const [dx, dz] = AROUND[s];
		const [gx, gz] = [x + dx, z + dz];
		if (!plain(gx, gz) || !plain(gx + dx, gz + dz) || open(gx + dz, gz + dx) || open(gx - dz, gz - dx) || built.some(holds(gx, gz))) return [];
		return [{ x, z, s, gx, gz, chest }];
	});
	while (ends.length) {
		const { x, z, s, gx, gz, chest } = ends.splice(roll(ends.length), 1)[0];
		if (roll(BARE) === 0) continue;
		const gate: Fixture = { id: `${bx},${bz},f:hoard`, kind: 'gate', ...middle(gx, gz), faces: s as Fixture['faces'], w: CELL, h: 2.5 };
		const kind = roll(WOUND) ? 'lever' : 'winch';
		const near = Array.from({ length: BLOCK * BLOCK }, (_, i) => [i % BLOCK, Math.floor(i / BLOCK)]).filter(([cx, cz]) => far(middle(cx, cz), gate) < NEAR + CELL / 2);
		const come = walked(gx, gz, s);
		const found = AROUND.flatMap(([dx, dz], d) =>
			near.flatMap(([cx, cz]): Fixture[] => {
				if (!plain(cx, cz) || cx + dx < 0 || cz + dz < 0 || cx + dx >= BLOCK || cz + dz >= BLOCK || open(cx + dx, cz + dz)) return [];
				const at = middle(cx, cz);
				const f: Fixture = { id: `${gate.id} ${kind}`, kind, x: at.x + (dx * CELL) / 2, z: at.z + (dz * CELL) / 2, faces: ((d + 2) % 4) as Fixture['faces'], works: [gate.id] };
				return far(f, gate) < NEAR && before(gate, at) > CELL / 2 && stands(f, kind) && strung(f, gate) && come.has(cz * BLOCK + cx) ? [f] : [];
			}),
		);
		if (!found.length) continue;
		const by = found[roll(found.length)];
		(made.fixtures ??= []).push(gate, by);
		chest.rich = true;
		// It is to be seen what the bars keep.
		const bare = AROUND.map(([dx, dz]) => ({ x: middle(x, z).x + dx * (CELL / 2 - 0.15), z: middle(x, z).z + dz * (CELL / 2 - 0.15) })).filter((p, d) => d !== s && far(p, chest) > 0.9);
		if (bare.length && !made.torches.some(holds(x, z))) made.torches.push({ ...bare[roll(bare.length)], y: 1.9 });
		const clear = (p: Spot) => far(p, gate) > 2 && far(p, by) > 2;
		made.heaps = made.heaps.filter(clear);
		made.foes = made.foes.filter(clear);
		gallery({ roll, made, id: `${bx},${bz}` }, by);
		return;
	}

	/** Whether there is nothing where it would stand or hang, nor where whoever works it would. */
	function stands(f: Fixture, kind: 'lever' | 'winch'): boolean {
		const o = out(f);
		const along = (p: Spot) => Math.abs((p.x - f.x) * o.z - (p.z - f.z) * o.x);
		const near = (p: Spot, wide: number) => before(f, p) > -0.3 && before(f, p) < 1.7 && along(p) < CLEAR[kind] + wide;
		return !made.props.some((p) => near(p, (PROPS[p.kind].long ?? PROPS[p.kind].w) / 2)) && ![...made.torches, ...(made.fixtures ?? [])].some((p) => near(p, 0.3));
	}
	/** Whether its chain runs under an ordinary ceiling all the way, and through no stone but that over the gate. */
	function strung(f: Fixture, gate: Fixture): boolean {
		const spots = route(f, gate);
		const last = spots[spots.length - 1];
		if (Math.abs(last.x - gate.x) > CELL / 2 + 0.01 || Math.abs(last.z - gate.z) > CELL / 2 + 0.01) return false;
		return spots.slice(1).every((to, i) => {
			const from = spots[i];
			const steps = Math.ceil(far(from, to) / 0.2);
			return Array.from({ length: steps + 1 }, (_, k) => cell({ x: from.x + ((to.x - from.x) * k) / Math.max(1, steps), z: from.z + ((to.z - from.z) * k) / Math.max(1, steps) })).every(
				([cx, cz]) => holds(...cell(gate))(middle(cx, cz)) || (plain(cx, cz) && !built.some((p) => 'kind' in p && (p.kind === 'door' || p.kind === 'wall' || p.kind === 'pillar' || p.kind === 'gate') && holds(cx, cz)(p))),
			);
		});
	}
	/** Every cell that can be walked to from before the bars, through no hidden wall and no other gate. */
	function walked(gx: number, gz: number, s: number): Set<number> {
		const shut = new Set(built.filter((p) => p.kind === 'wall' || p.kind === 'gate').map((p) => cell(p)[1] * BLOCK + cell(p)[0]));
		shut.add(gz * BLOCK + gx);
		const seen = new Set([(gz + AROUND[s][1]) * BLOCK + gx + AROUND[s][0]]);
		for (const c of seen)
			for (const [sx, sz] of AROUND) {
				const [nx, nz] = [(c % BLOCK) + sx, Math.floor(c / BLOCK) + sz];
				if (open(nx, nz) && !shut.has(nz * BLOCK + nx)) seen.add(nz * BLOCK + nx);
			}
		return seen;
	}
}
