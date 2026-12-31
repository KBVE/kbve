import { entomb, inter } from './crypt';
import { BLOCK, CELL, dice, MODULES, type Spot } from './dungeon';
import type { Fixture } from './fixture';
import { type Beside, bottles, candles, furnish, guard, heap, kindle, paintings, shrine, vases, vault, wear } from './furnish';
import { bar } from './hoard';
import { bounds, carve } from './hollow';
import { lodes } from './lode';
import { across, AROUND, haven, KEPT, landing, mix, PEACE, Side } from './modules';
import { type Plan, plan } from './plan';
import { type Block, BOWL, type PropKind, PROPS } from './props';
import { pave } from './road';
import { about, floored, shaft } from './shaft';
import { APART, dug, floorOf, LEVELS, MOUTHED, torchOf, within as inLevel } from './stairs';
import { grove, render } from './tallow';
import { pools } from './water';

/** How many carcasses lie in a great hall at most. */
const NESTS = 4;
/** How far from a bolted gate's middle all is kept clear, in metres. */
const CLEARS = 3.2;

/** The middle of a block's cell, in metres. */
const middle = (bx: number, bz: number) => (x: number, z: number): Spot => ({ x: (bx * BLOCK + x + 0.5) * CELL, z: (bz * BLOCK + z + 0.5) * CELL });

/** Where in a block there is room for things: along the walls of rooms, in corners, and in a hall in its corners, by its bare walls and before them. */
interface Places {
	against: Beside[];
	corners: Spot[];
	nooks: Spot[];
	bare: Spot[];
	walls: (Spot & { turn: number })[];
}

/** Digs every module that is come to, with its doors and pillars and what stands in passages, and says where there is room for more. */
function dig(drawn: Plan, bx: number, bz: number, made: Block): Places {
	const { roll, sides, back, inside, lift, road, cut, great, vast } = drawn;
	const { cave, works } = floorOf(bx);
	const { open } = made;
	const metres = middle(bx, bz);
	const past = cut && across(cut.m, cut.s);
	const barred = (m: number, s: number) => !!cut && ((m === cut.m && s === cut.s) || (m === past && s === (cut.s + 2) % 4));
	const side = (m: number, s: number) => (back[m] < 0 ? Side.wall : barred(m, s) ? Side.door : sides[m * 4 + s]);
	const put = (kind: PropKind, at: Spot, turned?: boolean) => made.props.push({ id: `${bx},${bz},${made.props.length}`, kind, ...at, ...(turned === undefined ? {} : { turned }) });
	const places: Places = { against: [], corners: [], nooks: [], bare: [], walls: [] };
	const { against, corners, nooks, bare, walls } = places;
	for (let m = 0; m < MODULES * MODULES; m++) {
		if (back[m] < 0) continue;
		const [i, j] = [m % MODULES, Math.floor(m / MODULES)];
		const [x, z] = [i * 2 + 1, j * 2 + 1];
		open[z * BLOCK + x] = 1;
		if (side(m, 0)) open[(z - 1) * BLOCK + x] = 1;
		if (side(m, 3)) open[z * BLOCK + x - 1] = 1;
		if (i && j && side(m, 0) === Side.wide && side(m, 3) === Side.wide && side(m - MODULES - 1, 1) === Side.wide && side(m - MODULES - 1, 2) === Side.wide) {
			open[(z - 1) * BLOCK + x - 1] = 1;
			if (roll(4) === 0 && !((great || vast) && inside[m] === 1) && !lift?.room.includes(m)) put(cave ? 'spire' : works ? 'taper' : 'pillar', metres(x - 1, z - 1));
		}
		// Rooms have doors; halls that only meet each other do not.
		const lifts = (s: number) => !!lift && (lift.room.includes(m) || lift.room.includes(across(m, s)));
		const room = (s: number) => inside[m] || (across(m, s) >= 0 && inside[across(m, s)]) || lifts(s);
		if ((!cave || lifts(0)) && side(m, 0) === Side.door && room(0)) put('door', metres(x, z - 1), false);
		if ((!cave || lifts(3)) && side(m, 3) === Side.door && room(3)) put('door', metres(x - 1, z), true);

		const at = metres(x, z);
		made.floor.push(at);
		if (road?.line.includes(m) || (cut && (m === cut.m || m === past)) || lift?.room.includes(m)) continue;
		const hall = (great || vast) && inside[m] === 1;
		const shut = AROUND.filter((_, s) => !side(m, s));
		if (inside[m] && !hall) for (const [dx, dz] of shut) against.push({ room: inside[m], clear: ![0, 1, 2, 3].some((s) => side(m, s) === Side.door), at: (out, along = 0) => ({ x: at.x + dx * out + Math.abs(dz) * along, z: at.z + dz * out + Math.abs(dx) * along }), middle: at });
		if (hall && ![0, 1, 2, 3].some((s) => side(m, s) === Side.door)) for (const [dx, dz] of shut) walls.push({ x: at.x + dx * (CELL / 2 - 0.6), z: at.z + dz * (CELL / 2 - 0.6), turn: Math.atan2(-dx, -dz) });
		AROUND.forEach(([dx, dz], s) => {
			const [ex, ez] = AROUND[(s + 1) % 4];
			const out = CELL / 2 - PROPS.vase.w / 2 - 0.1;
			if (!side(m, s) && !side(m, (s + 1) % 4)) (hall ? nooks : corners).push({ x: at.x + (dx + ex) * out, z: at.z + (dz + ez) * out });
		});
		const wide = [0, 1, 2, 3].filter((s) => side(m, s) === Side.wide).length;
		if (shut.length) {
			const [dx, dz] = shut[roll(shut.length)];
			const by = (out: number) => ({ x: at.x + dx * out, z: at.z + dz * out });
			const against = (kind: PropKind) => put(kind, by(CELL / 2 - PROPS[kind].w / 2 - 0.05));
			if (hall) {
				if (!cave && (i + j) % 2) made.torches.push({ ...by(CELL / 2 - 0.15), y: 1.9 });
				else bare.push(by(CELL / 2 - PROPS.chest.w / 2 - 0.05));
			}
			// A dead end is worth the walk.
			else if (shut.length === 3 && !wide) against('chest');
			else if (roll(cave ? DIM : inside[m] ? 3 : 5) === 0) made.torches.push({ ...by(CELL / 2 - 0.15), y: 1.9 });
			else if (wide && roll(3) === 0) {
				const kind = roll(8) === 0 ? 'chest' : roll(2) ? 'crate' : 'barrel';
				// What else stands in a room is for its purpose to say, and little is left lying in passages.
				if (kind === 'chest' || (!cave && !inside[m] && roll(3) === 0)) against(kind);
			}
			else if (wide && roll(8) === 0) made.foes.push(at);
		} else if (wide && !hall && roll(5) === 0) made.foes.push(at);
	}
	return places;
}

/** Makes the first room a great hall: a bowl of fire over its middle, a hoard in a corner, and where carcasses lie. */
function enhall({ inside, roll }: Plan, { nooks, bare }: Places, bx: number, bz: number, made: Block): void {
	const metres = middle(bx, bz);
	const all = [...inside.keys()].filter((m) => inside[m] === 1);
	const [low, high] = [all[0], all[all.length - 1]].map((m) => metres((m % MODULES) * 2 + 1, Math.floor(m / MODULES) * 2 + 1));
	const half = CELL / 2;
	made.hall = { id: `${bx},${bz}`, lo: { x: low.x - half, z: low.z - half }, hi: { x: high.x + half, z: high.z + half }, nests: [] };
	made.torches.push({ x: (low.x + high.x) / 2, z: (low.z + high.z) / 2, y: BOWL.y, hangs: true });
	// A door can stand beside every corner.
	const free = nooks.length ? nooks : bare;
	const hoard = free[roll(free.length)];
	made.props.push({ id: `${bx},${bz},${made.props.length}`, kind: 'chest', ...hoard, rich: true });
	made.hall.nests = [...nooks, ...bare].filter((s) => Math.hypot(s.x - hoard.x, s.z - hoard.z) > 3).slice(0, NESTS);
}

/** Hangs the gate in the wall between two passages, bolted on the side that is come to last. */
function hang(cut: NonNullable<Plan['cut']>, bx: number, bz: number, made: Block): void {
	const [dx, dz] = AROUND[cut.s];
	const at = middle(bx, bz)((cut.m % MODULES) * 2 + 1 + dx, Math.floor(cut.m / MODULES) * 2 + 1 + dz);
	// What stands there would be in the way of whoever draws the bolt.
	const clear = (p: Spot) => Math.hypot(p.x - at.x, p.z - at.z) > CLEARS;
	made.heaps = made.heaps.filter(clear);
	made.foes = made.foes.filter(clear);
	(made.fixtures ??= []).push({ id: `${bx},${bz},f:shortcut`, kind: 'gate', ...at, faces: cut.s as Fixture['faces'], w: CELL, h: 2.5, bolted: true });
}

/** Keeps the lift's room free of all but its doors. */
function empty(sunk: Plan['sunk'], bx: number, bz: number, made: Block): void {
	const off = (p: Spot) => !floored(sunk)(Math.floor(p.x / CELL) - bx * BLOCK, Math.floor(p.z / CELL) - bz * BLOCK);
	made.props = made.props.filter((p) => p.kind === 'door' || off(p));
	made.foes = made.foes.filter(off);
	made.heaps = made.heaps.filter(off);
}

/** Keeps foes away from where anyone starts, begins a road or comes down stairs. */
function pacify(seed: number, bx: number, bz: number, made: Block): void {
	const own = inLevel(bx);
	// A road may begin at the edge of the first block.
	const beside = Math.max(Math.abs(own), Math.abs(bz)) === 1 && haven(seed, bx - own, 0, block(seed, bx - own, 0));
	const landings = [-1, 0, 1].flatMap((i) => [-1, 0, 1].map((j) => landing(seed, bx + i, bz + j)));
	const calm = [haven(seed, bx, bz, made), beside, ...landings].filter((p) => !!p);
	if (calm.length) {
		const far = (p: Spot) => calm.every((c) => Math.hypot(p.x - c.x, p.z - c.z) >= PEACE);
		made.foes = made.foes.filter(far);
		for (const h of made.heaps) h.trap &&= far(h);
	}
}

/** One block of a world without edges, from nothing but the seed and where it is. */
export function block(seed: number, bx: number, bz: number): Block {
	const drawn = plan(seed, bx, bz);
	const { sides, back, held, wells, sunk, lift, road, cut, great, vast } = drawn;
	/** A cave has the same ways through it, but nobody built in it or furnished it. */
	const { cave, crypt, works } = floorOf(bx);
	const open = new Uint8Array(BLOCK * BLOCK);
	for (const s of wells) for (const [x, z] of dug(s)) open[(z - bz * BLOCK) * BLOCK + x - bx * BLOCK] = 1;
	const made: Block = { open, tall: new Uint8Array(BLOCK * BLOCK), arches: [], torches: [], props: [], foes: [], heaps: [], floor: [] };
	const places = dig(drawn, bx, bz, made);
	const { against, corners, walls } = places;
	if (road) pave(dice(mix(seed, bx, bz, 21)), road, bx, bz, (m, s) => back[m] < 0 || !sides[m * 4 + s], made);
	if (great) enhall(drawn, places, bx, bz, made);
	shrine(seed, bx, bz, against, made);
	for (const m of held) back[m] = KEPT;
	if (!cave) {
		kindle(dice(mix(seed, bx, bz, 13)), against, made);
		vault(seed, bx, bz, back, made, middle(bx, bz));
		if (crypt) inter(seed, bx, bz, against, made);
		else if (works) render(seed, bx, bz, against, made);
		else furnish(seed, bx, bz, against, made);
		vases(seed, bx, bz, corners, made);
	}
	heap(seed, bx, bz, against, made);
	candles(made);
	if (cave) wear(dice(mix(seed, bx, bz, 19)), bx, bz, wells, made, (x, z) => (vast && bounds(x, z)) || (!!lift && about(sunk)(x, z)));
	else {
		bottles(dice(mix(seed, bx, bz, 17)), made);
		if (!crypt && !works) paintings(dice(mix(seed, bx, bz, 18)), against, made, `${bx},${bz}`);
	}
	if (vast) carve(dice(mix(seed, bx, bz, 24)), bx, bz, made);
	if (cave && !great) {
		const wet = dice(mix(seed, bx, bz, 25));
		const clear = (x: number, z: number) => (lift && about(sunk)(x, z)) || wells.some((s) => Math.abs(x + bx * BLOCK - s.x - 1) < 4 && Math.abs(z + bz * BLOCK - s.z - 1) < 5);
		if (vast || wet(3)) made.pools = pools(wet, bx, bz, made, clear, vast ? 2 : 1, vast ? 12 + wet(8) : 5 + wet(5));
	}
	for (const s of wells) made.torches.push(torchOf(s));
	if (made.hall && Math.abs(inLevel(bx)) + Math.abs(bz) > 1) guard(dice(mix(seed, bx, bz, 15)), walls, made, `${bx},${bz}`);
	if (made.hall && works) grove(dice(mix(seed, bx, bz, 27)), walls, made);
	if (cut) hang(cut, bx, bz, made);
	if (lift) empty(sunk, bx, bz, made);
	const flights = wells.map((s) => [s.x - bx * BLOCK, s.z - bz * BLOCK]);
	if (!cave && !great && (inLevel(bx) || bz)) bar(dice(mix(seed, bx, bz, 51)), bx, bz, made, (x, z) => !(lift && about(sunk)(x, z)) && !flights.some(([sx, sz]) => x >= sx - 1 && x <= sx + 3 && z >= sz - 2 && z <= sz + 4));
	pacify(seed, bx, bz, made);
	if (crypt && !wells.length && !lift && (inLevel(bx) || bz)) entomb(seed, bx, bz, made);
	if (cave && !great) made.veins = lodes(seed, bx, bz, dice(mix(seed, bx, bz, 60)), made, (x, z) => (!!lift && about(sunk)(x, z)) || wells.some((s) => Math.abs(x + bx * BLOCK - s.x - 1) < 4 && Math.abs(z + bz * BLOCK - s.z - 1) < 5));
	return made;
}

/** A mark of how blocks are laid out: it is another as soon as what is made from the same seed is. */
export function laid(seed: number): string {
	let h = 0x811c9dc5;
	const { own, bz: bz0 } = shaft(seed);
	const near = [-1, 0, 1].flatMap((bx) => [-1, 0, 1].map((bz) => [bx, bz]));
	for (let level = 0; level < LEVELS; level++)
		for (const [bx, bz] of [...near, [own, bz0], ...MOUTHED]) {
			const { open, props, foes, heaps, torches, ledges, pools, fixtures = [] } = block(seed, level * APART + bx, bz);
			// To the centimetre, for the last digits are not the same in every browser.
			const all = `${open.join('')}${pools ? pools.cells.join('') : ''}${ledges ? [...ledges.lift, ...ledges.lean].map((v) => Math.round(v * 100)) : ''}${[...props, ...heaps, ...fixtures].map((p) => p.id)}${[...props, ...foes, ...heaps, ...torches, ...fixtures].map((p) => `${Math.round(p.x * 100)} ${Math.round(p.z * 100)}`)}`;
			for (let i = 0; i < all.length; i++) h = Math.imul(h ^ all.charCodeAt(i), 0x01000193);
		}
	return (h >>> 0).toString(36);
}

/** One stretch of a cave's wall in how many has a torch. */
const DIM = 12;
