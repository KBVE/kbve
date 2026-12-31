import { BOTTLES } from './bottle';
import { BLOCK, CELL, type Cells, dice, MODULES, type Spot } from './dungeon';
import { across, AROUND, haven, mix, PEACE } from './modules';
import { HEAPS } from './heap';
import { FRAME, HUNG, scaled } from './painting';
import { type Block, CANDLES, DRINKS, type Hall, JUG, type Prop, type PropKind, PROPS, set } from './props';
import { bunks, washhouse } from './quarters';
import type { Stair } from './stairs';

/** How many skeletons get up with the beast, in every hall but the one beside the start, and how far apart they lie, in metres. */
export const GUARDS = 2;
const SPREAD = 6;

/** One cell of rock beside a cave's floor in how many has worn away, and one cell of floor in how many has rock grown by its wall. */
const GONE = 3;
const GROWN = 7;

/** Wears away the rock beside a cave's floor, so that no way through it is straight or as wide for long, and has spires grow there. */
export function wear(roll: (n: number) => number, bx: number, bz: number, wells: Stair[], made: Block, keep: Cells = () => false): void {
	const was = made.open.slice();
	const is = (open: Uint8Array, x: number, z: number) => x >= 0 && z >= 0 && x < BLOCK && z < BLOCK && open[z * BLOCK + x] === 1;
	const here = ({ x, z }: Spot) => [Math.floor(x / CELL) - bx * BLOCK, Math.floor(z / CELL) - bz * BLOCK];
	// What hangs on a wall needs it there.
	const kept = made.torches.map(here);
	const apart = (x: number, z: number) => wells.some((s) => x >= s.x - bx * BLOCK - 1 && x <= s.x - bx * BLOCK + 3 && z >= s.z - bz * BLOCK && z <= s.z - bz * BLOCK + 4);
	for (let z = 1; z < BLOCK; z++)
		for (let x = 1; x < BLOCK; x++) {
			if (is(was, x, z) || apart(x, z) || keep(x, z) || !AROUND.some(([dx, dz]) => is(was, x + dx, z + dz))) continue;
			if (roll(GONE) === 0 && !kept.some(([tx, tz]) => Math.abs(tx - x) + Math.abs(tz - z) < 2)) made.open[z * BLOCK + x] = 1;
		}
	for (let z = 1; z < BLOCK; z++)
		for (let x = 1; x < BLOCK; x++) {
			const shut = AROUND.filter(([dx, dz]) => !is(made.open, x + dx, z + dz) && x + dx < BLOCK && z + dz < BLOCK);
			if (!is(made.open, x, z) || apart(x, z + 1) || !shut.length || roll(GROWN)) continue;
			const [dx, dz] = shut[roll(shut.length)];
			const out = CELL / 2 - PROPS.spire.w / 2;
			const at = { x: (bx * BLOCK + x + 0.5) * CELL + dx * out, z: (bz * BLOCK + z + 0.5) * CELL + dz * out };
			if (![...made.props, ...made.torches, ...made.foes, ...made.heaps].some((p) => Math.hypot(p.x - at.x, p.z - at.z) < 1.5)) made.props.push({ id: `${bx},${bz},s${made.props.length}`, kind: 'spire', ...at });
		}
}

/** A place along a room's wall, by the room, how far out it is from its module's middle and along the wall, and whether that has no door to swing there. */
export interface Beside {
	room: number;
	clear: boolean;
	at: (out: number, along?: number) => Spot;
	middle: Spot;
}

/** One block in how many has a shrine. */
const ODDS = 5;
/** How far what is put in afterwards is kept from what is there, in metres. */
const ROOMY = 1.1;

/** Makes one room of a block into a shrine, where no foe stands. `against` are the places along walls, by room. */
export function shrine(seed: number, bx: number, bz: number, against: Beside[], made: Block): void {
	const roll = dice(mix(seed, bx, bz, 8));
	if (roll(ODDS)) return;
	const free = against.map((a) => ({ room: a.room, at: a.at(CELL / 2 - PROPS.altar.w / 2 - 0.05) })).filter(({ at }) => ![...made.props, ...made.torches].some((p) => Math.hypot(p.x - at.x, p.z - at.z) < ROOMY));
	if (!free.length) return;
	const { room } = free[roll(free.length)];
	const spots = free.filter((f) => f.room === room);
	const { at } = spots[roll(spots.length)];
	const id = `${bx},${bz},${made.props.length}`;
	made.props.push({ id, kind: 'altar', ...at });
	made.torches.push({ ...at, y: PROPS.altar.h + 0.28, altar: id });
	made.foes = made.foes.filter((f) => !against.some((a) => a.room === room && a.middle.x === f.x && a.middle.z === f.z));
}

/** Hangs a torch in every room that has none. An altar's fire is not counted, as it goes out. */
export function kindle(roll: (n: number) => number, against: Beside[], made: Block): void {
	for (const room of new Set(against.map((a) => a.room))) {
		const here = against.filter((a) => a.room === room);
		if (made.torches.some((t) => !('altar' in t) && here.some(({ middle }) => Math.hypot(t.x - middle.x, t.z - middle.z) < CELL / 2))) continue;
		const free = here.map((a) => a.at(CELL / 2 - 0.15)).filter((at) => !made.props.some((p) => Math.hypot(p.x - at.x, p.z - at.z) < ROOMY));
		if (free.length) made.torches.push({ ...free[roll(free.length)], y: 1.9 });
	}
}

/** One block in how many has a heap of bones, one of those in how many a second, and one heap in how many only lies there. */
const HEAPED = 2;
const SECOND = 3;
const STILL = 3;

/** Heaps bones by the walls of rooms, clear of all else. None gets up in a shrine or near the start. */
export function heap(seed: number, bx: number, bz: number, against: Beside[], made: Block): void {
	const roll = dice(mix(seed, bx, bz, 14));
	if (roll(HEAPED)) return;
	const altar = made.props.find((p) => p.kind === 'altar');
	const holy = altar && against.find(({ middle }) => Math.hypot(middle.x - altar.x, middle.z - altar.z) < CELL / 2)?.room;
	const start = haven(seed, bx, bz, made);
	const far = (a: Spot, b: Spot) => Math.hypot(a.x - b.x, a.z - b.z);
	for (let n = roll(SECOND) ? 1 : 2, i = 0; i < n; i++) {
		const free = against
			.filter((a) => a.clear && a.room !== holy)
			.map((a) => ({ ...a.at(CELL / 2 - 0.6), turn: Math.atan2(a.middle.x - a.at(1).x, a.middle.z - a.at(1).z) }))
			.filter((at) => !made.props.some((p) => far(p, at) < (p.kind === 'wall' ? 2 : 1.3)) && ![...made.foes, ...made.heaps].some((f) => far(f, at) < 2.5));
		if (!free.length) return;
		const at = free[roll(free.length)];
		const trap = roll(STILL) > 0 && !(start && far(at, start) < PEACE);
		made.heaps.push({ id: `${bx},${bz},h${i}`, ...at, turn: at.turn + (roll(64) / 64 - 0.5) * 1.4, which: roll(HEAPS), trap });
	}
}

export const within = ({ lo, hi }: Hall, { x, z }: Spot) => x > lo.x && x < hi.x && z > lo.z && z < hi.z;
/** As far past a door as `at` is before it. */
export const beyond = (p: Spot, at: Spot) => ({ x: 2 * p.x - at.x, z: 2 * p.z - at.z });

/** Lays those who guard a hall by its walls, clear of all else there. */
export function guard(roll: (n: number) => number, walls: (Spot & { turn: number })[], made: Block, id: string): void {
	const far = (a: Spot, b: Spot) => Math.hypot(a.x - b.x, a.z - b.z);
	const clear = walls.filter((at) => ![...made.props, ...made.hall!.nests].some((p) => far(p, at) < 1.5));
	for (let i = 0; i < GUARDS; i++) {
		const free = clear.filter((at) => !made.heaps.some((h) => h.guard && far(h, at) < SPREAD));
		if (!free.length) return;
		made.heaps.push({ id: `${id},g${i}`, ...free[roll(free.length)], which: roll(HEAPS), trap: false, guard: true });
	}
}

/** Of how many such places one has a bottle. */
const DRY = 3;

export function bottles(roll: (n: number) => number, made: Block): void {
	for (const p of [...made.props])
		DRINKS[p.kind]?.forEach((at, i) => {
			if (!roll(DRY)) made.props.push({ id: `${p.id},b${i}`, kind: 'bottle', ...set(p, at), y: at.y, on: p.id, which: roll(BOTTLES) });
		});
}

/** One bare stretch of a room's wall in how many has a painting, and how far that is kept from torches and from what is as tall as it hangs, in metres. */
const BARE = 3;
const ROOM = 1.15;
/** How high the middle of a painting is. */
const LEVEL = 1.62;

export function paintings(roll: (n: number) => number, against: Beside[], made: Block, id: string): void {
	const tall = [...made.torches, ...made.props.filter((p) => !p.on && PROPS[p.kind].h > LEVEL - FRAME.h / 2)];
	for (const { clear, at: by, middle } of against) {
		const which = roll(HUNG);
		const at = by(CELL / 2 - FRAME.deep / 2);
		// Not on a cracked wall, which is half a cell behind it.
		if (roll(BARE) || !clear || tall.some((p) => Math.hypot(p.x - at.x, p.z - at.z) < ('kind' in p && p.kind === 'wall' ? CELL * 0.8 : ROOM))) continue;
		made.props.push({ id: `${id},p${made.props.length}`, kind: 'painting', ...at, turned: at.x !== middle.x, y: LEVEL - (FRAME.h * scaled(which)) / 2, on: 'wall', which });
	}
}

/** Lights every table and altar, and one shelf of two. */
export function candles(made: Block): void {
	for (const p of [...made.props]) {
		if (p.kind === 'shelf' && (Math.floor(p.x / CELL) + Math.floor(p.z / CELL)) % 2) continue;
		// An altar has no long side of its own; its candles stand along the wall behind it.
		const off = ({ x, z }: Spot) => [x, z].map((v) => Math.abs(v - (Math.floor(v / CELL) + 0.5) * CELL));
		const turned = p.kind === 'altar' ? off(p)[0] > off(p)[1] : p.turned;
		CANDLES[p.kind]?.forEach((at, i) => made.props.push({ id: `${p.id},c${i}`, kind: 'candle', ...set(p, at, turned), y: at.y, on: p.id }));
	}
}

/** What a room is for. One is as likely as it is often here. */
const PURPOSES = ['store', 'store', 'dining', 'dining', 'study', 'study', 'bunks', 'washhouse', 'bare'] as const;
/** Most places along the walls a storeroom fills, and most shelves a study has. */
const STORES = 4;
const BOOKED = 3;

/** Gives each room a purpose, and stands along its walls what that calls for. A shrine and the great hall have theirs. */
export function furnish(seed: number, bx: number, bz: number, against: Beside[], made: Block): void {
	const roll = dice(mix(seed, bx, bz, 10));
	const put = (kind: PropKind, at: Spot, turned?: boolean) => made.props.push({ id: `${bx},${bz},${made.props.length}`, kind, ...at, ...(turned === undefined ? {} : { turned }) });
	const start = haven(seed, bx, bz, made);
	const same = (a: Spot, b: Spot | null) => a.x === b?.x && a.z === b.z;
	const altar = made.props.find((p) => p.kind === 'altar');
	const holy = altar && against.find(({ middle }) => Math.hypot(middle.x - altar.x, middle.z - altar.z) < CELL / 2)?.room;

	for (const room of new Set(against.map((a) => a.room))) {
		const purpose = PURPOSES[roll(PURPOSES.length)];
		if (room === holy || purpose === 'bare') continue;
		const walls = against.filter((a) => a.room === room && a.clear && !same(a.middle, start) && !made.foes.some((f) => same(a.middle, f)));
		/** Picks a place for one of `kind`, the rest of what it needs reaching `wide` to either side. */
		const pick = (kind: PropKind, wide = 0) => {
			const free = walls
				.map((wall) => ({ wall, at: wall.at(CELL / 2 - PROPS[kind].w / 2 - 0.1), turned: wall.at(1).x !== wall.middle.x }))
				.filter(({ at }) => !made.props.some((p) => Math.hypot(p.x - at.x, p.z - at.z) < (p.kind === 'wall' ? 2 : 1.6) + wide))
				// A shelf would hide a torch.
				.filter(({ at }) => kind !== 'shelf' || !made.torches.some((t) => Math.hypot(t.x - at.x, t.z - at.z) < 1));
			return free.length ? free[roll(free.length)] : null;
		};
		const dine = (stools: number) => {
			const found = pick('table');
			if (!found) return;
			const { wall, at, turned } = found;
			put('table', at, turned);
			const { id } = made.props[made.props.length - 1];
			const [x, z] = turned ? [JUG.z, -JUG.x] : [JUG.x, JUG.z];
			made.props.push({ id: `${bx},${bz},${made.props.length}`, kind: 'jug', x: at.x + x, z: at.z + z, y: PROPS.table.h, on: id });
			const out = PROPS.table.long! / 2 + PROPS.stool.w / 2 + 0.05;
			const side = roll(2) ? 1 : -1;
			for (const end of [side, -side].slice(0, stools)) put('stool', wall.at(CELL / 2 - PROPS.table.w / 2 - 0.1, end * out));
		};
		const stack = () => {
			const found = pick('crate', 0.45);
			if (!found) return;
			const kinds = Array.from({ length: 1 + roll(3) }, () => (roll(2) ? 'crate' : 'barrel') as PropKind);
			// Three crates are longer than the wall of a corner.
			if (kinds.length > 2) kinds[1] = 'barrel';
			const widths = kinds.map((k) => PROPS[k].w + 0.02);
			let along = -widths.reduce((a, b) => a + b, 0) / 2;
			kinds.forEach((kind, i) => {
				put(kind, found.wall.at(CELL / 2 - PROPS[kind].w / 2 - 0.05, along + widths[i] / 2));
				along += widths[i];
			});
		};
		const quarters = { roll, walls, made, id: `${bx},${bz}` };
		if (purpose === 'bunks') bunks(quarters);
		else if (purpose === 'washhouse') washhouse(quarters);
		else if (purpose === 'store') for (let n = 2 + roll(STORES - 1); n > 0; n--) stack();
		else if (purpose === 'dining') {
			for (let n = 1 + roll(2); n > 0; n--) dine(2);
			const found = pick('barrel');
			if (found) put('barrel', found.wall.at(CELL / 2 - PROPS.barrel.w / 2 - 0.05));
		} else {
			for (let n = 1 + roll(BOOKED); n > 0; n--) {
				const found = pick('shelf');
				if (found) put('shelf', found.at, found.turned);
			}
			dine(1);
		}
	}
}

/** One clear corner in how many has a vase, and how many a block may have. */
const CORNERS = 4;
const VASES = 6;

/** Stands vases in corners, well clear of all else: nobody could be pushed out of a narrow gap between. */
export function vases(seed: number, bx: number, bz: number, corners: Spot[], made: Block): void {
	const roll = dice(mix(seed, bx, bz, 9));
	const free = corners.filter((at) => !made.props.some((p) => Math.hypot(p.x - at.x, p.z - at.z) < (p.kind === 'wall' ? 1.9 : 1.2)));
	for (const at of free.filter(() => roll(CORNERS) === 0).slice(0, VASES)) made.props.push({ id: `${bx},${bz},${made.props.length}`, kind: 'vase', ...at });
}

/** One block in how many has nothing hidden, and how far a cracked wall is kept from what stands against walls, in metres. */
const PLAIN = 3;
const CLEAR = 1.8;

/** Hollows a vault out of the rock beside some floor, behind a wall that can be broken. `back` is what is floor. */
export function vault(seed: number, bx: number, bz: number, back: Int16Array, made: Block, metres: (x: number, z: number) => Spot): void {
	// Its own dice, so that the rest of the block is the same with or without it.
	const roll = dice(mix(seed, bx, bz, 7));
	if (roll(PLAIN) === 0) return;
	const middle = (m: number) => [(m % MODULES) * 2 + 1, Math.floor(m / MODULES) * 2 + 1];
	const rock = (m: number) => m >= 0 && back[m] === -1;
	const ways: { m: number; s: number; at: Spot }[] = [];
	for (let m = 0; m < back.length; m++)
		for (let s = 0; rock(m) && s < 4; s++) {
			const from = across(m, s);
			const [x, z] = middle(m);
			const at = metres(x + AROUND[s][0], z + AROUND[s][1]);
			if (from >= 0 && back[from] >= 0 && ![...made.props, ...made.torches].some((p) => Math.hypot(p.x - at.x, p.z - at.z) < CLEAR)) ways.push({ m, s, at });
		}
	if (!ways.length) return;
	const { m, s, at } = ways[roll(ways.length)];
	const carve = (x: number, z: number) => (made.open[z * BLOCK + x] = 1);
	const [x, z] = middle(m);
	carve(x, z);
	carve(x + AROUND[s][0], z + AROUND[s][1]);
	const put = (kind: PropKind, to: Spot, more: Partial<Prop>) => made.props.push({ id: `${bx},${bz},${made.props.length}`, kind, ...to, ...more });
	put('wall', at, { turned: s % 2 === 1 });

	// On into more rock, if there is any.
	const on = [0, 1, 2, 3].filter((k) => k !== s && rock(across(m, k)));
	let [end, out] = [m, (s + 2) % 4];
	if (on.length) {
		out = on[roll(on.length)];
		end = across(m, out);
		carve(x + AROUND[out][0], z + AROUND[out][1]);
		carve(...(middle(end) as [number, number]));
	}
	const by = (of: number, way: number, far: number) => {
		const c = metres(...(middle(of) as [number, number]));
		return { x: c.x + AROUND[way][0] * far, z: c.z + AROUND[way][1] * far };
	};
	put('chest', by(end, out, CELL / 2 - PROPS.chest.w / 2 - 0.05), { rich: true });
	const bare = [0, 1, 2, 3].find((k) => k !== s && k !== out)!;
	made.torches.push({ ...by(m, bare, CELL / 2 - 0.15), y: 1.9 });
}
