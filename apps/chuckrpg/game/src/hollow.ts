import { BLOCK, CELL, type Spot } from './dungeon';
import { AROUND } from './modules';
import { type Block, BOWL } from './props';
import { GRAND } from './room';

/** How much higher each shelf of a cavern is than the last, which can just be jumped, and how high its ceiling is, in metres. */
export const SHELF = 0.85;
export const LID = SHELF * 8;
/** How many modules a cavern is across, and the first and last of its cells in its block. */
export const VAST = 6;
const [LOW, HIGH] = [3, 13];
/** How many fins of rock stand in one at most, and how many live there. */
const FINS = 4;
const LIVES = 4;
/** How many cells those keep from where one comes in. */
const CALM = 3;

/** The floor of a cavern, cell by cell of its block: how high it is, or where it begins, and whether it rises by a shelf toward +z, 1, or away from it, -1. */
export interface Ledges {
	lift: Float32Array;
	lean: Int8Array;
}

export const inside = (x: number, z: number): boolean => x >= LOW && x <= HIGH && z >= LOW && z <= HIGH;

/** Whether a cell is of a cavern or the rock close round it. */
export const bounds = (x: number, z: number): boolean => x >= LOW - 1 && x <= HIGH + 1 && z >= LOW - 1 && z <= HIGH + 1;

/** How high a cell's floor is, `t` of the way along it toward +z. */
export function bed({ lift, lean }: Ledges, i: number, t: number): number {
	return lift[i] + (lean[i] && SHELF * (lean[i] > 0 ? t : 1 - t));
}

/** Whether one can walk from a cell to the one `dx`, `dz` from it. */
export function leads(ledges: Ledges, x: number, z: number, dx: number, dz: number): boolean {
	const [from, to] = [z * BLOCK + x, (z + dz) * BLOCK + x + dx];
	if (dx && (ledges.lean[from] || ledges.lean[to])) return false;
	return Math.abs(bed(ledges, from, dz > 0 ? 1 : 0) - bed(ledges, to, dz > 0 ? 0 : 1)) < 0.01;
}

/** Makes a cavern's floor: shelves with ramps up to them, fins of rock that hide what is round the next bend, and one fire far off over the highest. */
export function carve(roll: (n: number) => number, bx: number, bz: number, made: Block): void {
	const { open } = made;
	const ledges: Ledges = { lift: new Float32Array(BLOCK * BLOCK), lean: new Int8Array(BLOCK * BLOCK) };
	const { lift, lean } = ledges;
	const cells = Array.from({ length: BLOCK * BLOCK }, (_, i) => i).filter((i) => inside(i % BLOCK, Math.floor(i / BLOCK)) && open[i]);
	const round = (i: number) => AROUND.map(([dx, dz]) => ({ dx, dz, to: i + dz * BLOCK + dx }));
	const entries = cells.filter((i) => round(i).some(({ to }) => open[to] && !inside(to % BLOCK, Math.floor(to / BLOCK))));
	const flat = (i: number) => open[i] === 1 && inside(i % BLOCK, Math.floor(i / BLOCK)) && !lift[i] && !lean[i] && !entries.includes(i);
	const whole = () => {
		const seen = new Set(entries.slice(0, 1));
		for (const i of seen) for (const { dx, dz, to } of round(i)) if (open[to] && inside(to % BLOCK, Math.floor(to / BLOCK)) && leads(ledges, i % BLOCK, Math.floor(i / BLOCK), dx, dz)) seen.add(to);
		return cells.every((i) => !open[i] || seen.has(i));
	};
	/** Does something to the floor, unless that cuts any of it off. */
	const attempt = (does: () => void): boolean => {
		const was = [open.slice(), lift.slice(), lean.slice()] as const;
		does();
		if (whole()) return true;
		open.set(was[0]);
		lift.set(was[1]);
		lean.set(was[2]);
		return false;
	};
	const at = (i: number): Spot => ({ x: (bx * BLOCK + (i % BLOCK) + 0.5) * CELL, z: (bz * BLOCK + Math.floor(i / BLOCK) + 0.5) * CELL });

	/** A shelf `w` by `d` with a ramp up to one end, and another shelf on the `upper` rows of the other. Returns the cells of the highest. */
	const shelf = (w: number, d: number, upper: number): number[] | null => {
		const [x0, z0, way] = [LOW + roll(HIGH - LOW + 2 - w), LOW + roll(HIGH - LOW + 2 - d), roll(2) ? 1 : -1];
		const row = (k: number) => (way > 0 ? z0 + k : z0 + d - 1 - k);
		const cell = (i: number, k: number) => row(k) * BLOCK + x0 + i;
		const [first, second] = [roll(w), roll(w)];
		// One that stands free is only an obstacle.
		if (x0 > LOW && x0 + w <= HIGH && row(d - 1) !== LOW && row(d - 1) !== HIGH) return null;
		const all = Array.from({ length: w * d }, (_, n) => cell(n % w, Math.floor(n / w)));
		if (![...all, cell(first, -1)].every(flat)) return null;
		const done = attempt(() => {
			all.forEach((i, n) => (lift[i] = Math.floor(n / w) >= d - upper ? SHELF * 2 : SHELF));
			lean[cell(first, -1)] = way;
			if (upper) lean[cell(second, d - upper - 1)] = way;
		});
		return done ? all.slice(w * (d - (upper || d))) : null;
	};
	let top: number[] | null = null;
	for (let t = 0; t < 900 && !top; t++) top = t < 500 ? shelf(4 + roll(2), 5, 2) : shelf(3, 4, 1);
	for (let t = 0, n = 0; t < 60 && n < 1; t++) if (shelf(2 + roll(2), 2 + roll(2), 0)) n++;
	for (let t = 0, n = 0; t < 60 && n < FINS; t++) {
		const [i, along, long] = [cells[roll(cells.length)], roll(2) ? 1 : BLOCK, 2 + roll(2)];
		const fin = Array.from({ length: long }, (_, k) => i + along * k);
		if (fin.every(flat) && attempt(() => fin.forEach((c) => (open[c] = 0)))) n++;
	}

	const own = ({ x, z }: Spot) => {
		const [cx, cz] = [Math.floor(x / CELL) - bx * BLOCK, Math.floor(z / CELL) - bz * BLOCK];
		return inside(cx, cz) ? cz * BLOCK + cx : -1;
	};
	const low = (p: Spot) => own(p) < 0 || (open[own(p)] === 1 && !lift[own(p)] && !lean[own(p)]);
	made.ledges = ledges;
	made.props = made.props.filter(low);
	made.heaps = made.heaps.filter(low);
	made.floor = made.floor.filter(low);
	made.torches = made.torches.filter((t) => own(t) < 0);
	const far = (i: number) => Math.min(...entries.map((e) => Math.abs((e % BLOCK) - (i % BLOCK)) + Math.abs(Math.floor(e / BLOCK) - Math.floor(i / BLOCK))));
	const free = cells.filter((i) => open[i] && !lean[i] && far(i) > CALM && !made.props.some((p) => own(p) === i));
	made.foes = made.foes.filter((p) => own(p) < 0);
	for (let n = 0; n < LIVES && free.length; n++) made.foes.push(at(free.splice(roll(free.length), 1)[0]));
	if (!top) return;
	const middle = top.map(at).reduce((m, p) => ({ x: m.x + p.x / top.length, z: m.z + p.z / top.length }), { x: 0, z: 0 });
	made.torches.push({ ...middle, y: BOWL.y + LID - GRAND, hangs: true });
	const under = top[roll(top.length)];
	made.foes = made.foes.filter((p) => own(p) !== under);
	made.props.push({ id: `${bx},${bz},l${made.props.length}`, kind: 'chest', ...at(under), y: lift[under] });
}
