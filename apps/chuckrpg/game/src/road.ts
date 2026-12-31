import { BLOCK, CELL, MODULES, type Spot } from './dungeon';
import { AROUND, Side, across, join } from './modules';
import { floorOf } from './stairs';
import { BOWL, PROPS, type Block, type PropKind } from './props';

/** The wide way through a block. It is two cells across: the line its modules are on, and the cell beside that to the east or the south. */
export interface Road {
	/** Its modules, from one end to the other. */
	line: number[];
	/** The modules beside the second cell: the way to each from the line, and whether a lesser way goes through it. */
	flanks: Map<number, { s: number; through: boolean }>;
	/** The module where it turns in a court, if it does: that reaches into the ones to the east and the south of it. */
	court?: number;
}

/** The fewest modules worth calling a road, and one module beside it in how many lets another way through. */
const LEAST = 5;
const THROUGH = 3;

const EAST = 1;
const SOUTH = 2;
const column = (m: number) => m % MODULES;
const row = (m: number) => Math.floor(m / MODULES);
const steps = (from: number, to: number) => Array.from({ length: Math.abs(to - from) }, (_, i) => from + Math.sign(to - from) * i);

/** A road from one module to another, with its sides set, or null if there is none that keeps out of `rock` and goes `straight` on for so many modules first. It stays clear of the last row and column, which have no room beside them. One that goes `round` runs north from where it begins, and comes to its end from there. */
export function survey(roll: (n: number) => number, sides: Int8Array, rock: number[], from: number, to: number, straight = 0, round = false): Road | null {
	const inside = (v: number) => Math.min(MODULES - 2, v);
	const [x0, z0, x1, z1] = [column(from), row(from), column(to), row(to)].map(inside);
	const between = (a: number, b: number) => Math.min(a, b) + roll(Math.abs(a - b) + 1);
	const [mx, mz] = [between(x0, x1), between(z0, z1)];
	const ways = [[[x0, z0], [mx, z0], [mx, z1], [x1, z1]], [[x0, z0], [x0, mz], [x1, mz], [x1, z1]], [[x0, z0], [x1, z0], [x1, z1]], [[x0, z0], [x0, z1], [x1, z1]]];
	if (round) ways.splice(0, ways.length, ...Array.from({ length: Math.min(z0, z1) }, (_, z) => [[x0, z0], [x0, z], [x1, z], [x1, z1]]));
	for (let first = roll(2), k = 0; k < ways.length; k++) {
		const turns = ways[k < 2 && !round ? (first + k) % 2 : k];
		const line = turns.slice(1).flatMap(([x, z], i) => {
			const [fx, fz] = turns[i];
			return fx === x ? steps(fz, z).map((j) => j * MODULES + x) : steps(fx, x).map((i) => z * MODULES + i);
		});
		line.push(z1 * MODULES + x1);
		const turn = line.findIndex((m, i) => column(m) !== column(line[0]) && row(m) !== row(line[0]));
		if (line.length < LEAST || (turn >= 0 && turn <= straight) || line.some((m) => rock.includes(m))) continue;
		const flanks: Road['flanks'] = new Map();
		for (let i = 0; i + 1 < line.length; i++) {
			const s = column(line[i]) === column(line[i + 1]) ? EAST : SOUTH;
			for (const m of [line[i], line[i + 1]]) if (!line.includes(across(m, s))) flanks.set(across(m, s), { s, through: false });
		}
		if ([...flanks.keys()].some((m) => rock.includes(m))) continue;
		const court = line.find((m, i) => i > 0 && i + 1 < line.length && Math.abs(line[i + 1] - line[i - 1]) % MODULES !== 0 && row(line[i + 1]) !== row(line[i - 1]) && ![...rock, ...line].includes(m + MODULES + 1));
		if (court !== undefined && !flanks.has(court + MODULES + 1)) flanks.set(court + MODULES + 1, { s: EAST, through: false });
		for (let i = 0; i + 1 < line.length; i++) join(sides, line[i], AROUND.findIndex((_, s) => across(line[i], s) === line[i + 1]), Side.door);
		for (const [m, f] of flanks) {
			const on = across(m, f.s);
			f.through = on >= 0 && !line.includes(on) && !flanks.has(on) && !rock.includes(on) && roll(THROUGH) === 0;
			for (let s = 0; s < 4; s++) if (sides[m * 4 + s] < 0) join(sides, m, s, f.through && s % 2 === f.s % 2 ? Side.door : Side.wall);
		}
		return { line, flanks, court };
	}
	return null;
}

/** One arch for how many modules of road, one module in how many has someone standing in it, and how high its torches are. */
const ARCHED = 2;
const MET = 7;
const TORCH = 1.9;

/** Opens a road's cells, and stands in the niches beside it what is to be found there. `shut` says whether a side of a module is a wall. */
export function pave(roll: (n: number) => number, { line, flanks, court }: Road, bx: number, bz: number, shut: (m: number, s: number) => boolean, made: Block): void {
	const [x0, z0] = [bx * BLOCK, bz * BLOCK];
	const cell = (m: number) => [column(m) * 2 + 1, row(m) * 2 + 1];
	const open = (x: number, z: number) => (made.open[z * BLOCK + x] = made.tall[z * BLOCK + x] = 1);
	const at = (x: number, z: number): Spot => ({ x: (x0 + x + 0.5) * CELL, z: (z0 + z + 0.5) * CELL });
	const put = (kind: PropKind, to: Spot, turned?: boolean) => made.props.push({ id: `${bx},${bz},${made.props.length}`, kind, ...to, ...(turned === undefined ? {} : { turned }) });

	const way = (i: number) => (column(line[i]) === column(line[i + 1]) ? EAST : SOUTH);
	for (let i = 0; i + 1 < line.length; i++) {
		const [[ax, az], [cx, cz]] = [cell(line[i]), cell(line[i + 1])];
		const [dx, dz] = AROUND[way(i)];
		for (let k = 0; k <= 2; k++) {
			const [x, z] = [ax + ((cx - ax) * k) / 2, az + ((cz - az) * k) / 2];
			open(x, z);
			open(x + dx, z + dz);
		}
		if (i && way(i) !== way(i - 1)) open(ax + 1, az + 1);
	}

	const about = court === undefined ? [] : [court, court + 1, court + MODULES, court + MODULES + 1];
	if (court !== undefined) {
		const [x, z] = cell(court);
		for (let i = 0; i < 9; i++) open(x + (i % 3), z + Math.floor(i / 3));
		const middle = at(x + 1, z + 1);
		put(floorOf(bx).works ? 'vat' : 'well', middle);
		made.torches.push({ ...middle, y: BOWL.y, hangs: true });
	}

	for (const [m, { s }] of flanks) {
		if (about.includes(m) || !shut(m, (s + 2) % 4) || roll(2)) continue;
		const [x, z] = cell(m);
		made.open[z * BLOCK + x] = 1;
		const [dx, dz] = AROUND[s];
		const c = at(x, z);
		made.floor.push(c);
		const back = (out: number, along = 0) => ({ x: c.x + dx * out + dz * along, z: c.z + dz * out + dx * along });
		const against = (kind: PropKind, along = 0, turned?: boolean) => put(kind, back(CELL / 2 - PROPS[kind].w / 2 - 0.08, along), turned);
		const what = roll(6);
		if (what === 0) against('shelf', 0, s === EAST);
		else if (what === 1) [-0.62, 0.35].forEach((along, i) => against(i ? 'crate' : 'barrel', along));
		else if (what === 2) made.foes.push(c);
		else {
			made.torches.push({ ...back(CELL / 2 - 0.15), y: TORCH });
			if (what === 3) against('chest');
			else if (what === 4) for (const along of [-0.85, 0.85]) against('vase', along);
		}
	}

	for (let i = 0, last = -ARCHED; i + 1 < line.length; i++) {
		const [[ax, az], [cx, cz], [dx, dz]] = [cell(line[i]), cell(line[i + 1]), AROUND[way(i)]];
		const [x, z] = [(ax + cx) / 2, (az + cz) / 2];
		// Both its piers need a wall to stand against.
		if (i - last < ARCHED || [-1, 2].some((k) => made.open[(z + dz * k) * BLOCK + x + dx * k])) continue;
		last = i;
		const on = at(x + dx / 2, z + dz / 2);
		made.arches.push({ ...on, turned: way(i) === SOUTH });
	}

	const [from, to] = [cell(line[0]), cell(line[1])];
	const [dx, dz] = AROUND[way(0)];
	const head = at(from[0] + dx / 2, from[1] + dz / 2);
	made.head = { ...head, yaw: Math.atan2(from[0] - to[0], from[1] - to[1]) };

	line.forEach((m, i) => {
		const s = i + 1 < line.length ? way(i) : way(i - 1);
		if (i && i + 1 < line.length && way(i - 1) !== s) return;
		const [x, z] = cell(m);
		const [dx, dz] = AROUND[s];
		const solid = (k: number) => !made.open[(z + dz * k) * BLOCK + x + dx * k];
		// Two lamps that face each other say that this is the road.
		if (i % 2 || !i) {
			const out = CELL / 2 - 0.15;
			const [near, far] = [at(x, z), at(x + dx, z + dz)];
			if (solid(-1)) made.torches.push({ x: near.x - dx * out, z: near.z - dz * out, y: TORCH });
			if (solid(2)) made.torches.push({ x: far.x + dx * out, z: far.z + dz * out, y: TORCH });
		} else if (roll(MET) === 0) made.foes.push(at(x, z));
	});
}
