import { Mesh, MeshBasicMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { CELL, BLOCK, SPAN } from './dungeon';
import { out } from './fixture';
import { scaled } from './painting';
import { Chambers } from './chambers';
import { PEACE } from './modules';
import { block } from './layout';
import { gate } from './plan';
import { PROPS } from './props';
import { APART, LEVELS } from './stairs';
import { Warren } from './warren';
import { Walker } from './walker';

const PLACES = Array.from({ length: 600 }, (_, i) => [i % 7, (i % 30) - 15, Math.floor(i / 30) - 10] as const);

describe('the warren', () => {
	it('makes a block the same whoever asks first, and others different', () => {
		expect(block(7, -3, 5)).toEqual(block(7, -3, 5));
		const [a, b] = [new Warren(7), new Warren(7)];
		a.block(4, 4);
		expect(a.block(-2, 1)).toEqual(b.block(-2, 1));
		expect(new Set(PLACES.map(([s, x, z]) => block(s, x, z).open.join(''))).size).toBe(PLACES.length);
	});

	it('joins every floor in a block to every doorway of it', () => {
		for (const [seed, bx, bz] of PLACES) {
			const { open } = block(seed, bx, bz);
			const from = open.indexOf(1);
			const seen = new Set([from]);
			for (const c of seen)
				for (const [dx, dz] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
					const [x, z] = [(c % BLOCK) + dx, Math.floor(c / BLOCK) + dz];
					if (x >= 0 && z >= 0 && x < BLOCK && z < BLOCK && open[z * BLOCK + x]) seen.add(z * BLOCK + x);
				}
			expect(seen.size).toBe(open.reduce((n, o) => n + o, 0));
			const doors = { north: gate(seed, bx, bz, 'north'), west: gate(seed, bx, bz, 'west'), east: gate(seed, bx + 1, bz, 'west'), south: gate(seed, bx, bz + 1, 'north') };
			expect(Math.max(doors.east, doors.south)).toBeGreaterThanOrEqual(0);
			if (doors.north >= 0) expect(seen.has(doors.north * 2 + 1)).toBe(true);
			if (doors.west >= 0) expect(seen.has((doors.west * 2 + 1) * BLOCK)).toBe(true);
			if (doors.east >= 0) expect(seen.has((doors.east * 2 + 1) * BLOCK + BLOCK - 1)).toBe(true);
			if (doors.south >= 0) expect(seen.has((BLOCK - 1) * BLOCK + doors.south * 2 + 1)).toBe(true);
		}
	});

	it('has enough in it to be worth walking', () => {
		const all = PLACES.map(([s, x, z]) => block(s, x, z));
		const mean = (f: (b: (typeof all)[0]) => number) => all.reduce((n, b) => n + f(b), 0) / all.length;
		const found = { floor: mean((b) => b.floor.length), torches: mean((b) => b.torches.length), foes: mean((b) => b.foes.length), breakable: mean((b) => b.props.filter((p) => PROPS[p.kind].blows).length) };
		expect(found.floor).toBeGreaterThan(20);
		expect(found.torches).toBeGreaterThan(4);
		expect(found.breakable).toBeGreaterThan(2);
		expect(found.foes).toBeGreaterThan(0.3);
	});

	it('has a torch in every room with a table', () => {
		let tables = 0;
		for (const [s, x, z] of PLACES) {
			const { props, torches } = block(s, x, z);
			const { open } = new Warren(s);
			const shut = new Set(props.filter((p) => p.kind === 'door' || p.kind === 'wall').map((p) => `${Math.floor(p.x / CELL)},${Math.floor(p.z / CELL)}`));
			for (const table of props.filter((p) => p.kind === 'table')) {
				const room = new Set<string>();
				const queue = [[Math.floor(table.x / CELL), Math.floor(table.z / CELL)]];
				for (const [i, j] of queue) {
					if (room.has(`${i},${j}`) || shut.has(`${i},${j}`) || Math.floor(i / BLOCK) !== x || Math.floor(j / BLOCK) !== z || !open(i, j)) continue;
					room.add(`${i},${j}`);
					queue.push([i + 1, j], [i - 1, j], [i, j + 1], [i, j - 1]);
				}
				expect(torches.some((t) => room.has(`${Math.floor(t.x / CELL)},${Math.floor(t.z / CELL)}`))).toBe(true);
				tables++;
			}
		}
		expect(tables).toBeGreaterThan(10);
	});

	it('leaves no floor cut off in a thousand blocks of every level', () => {
		for (let i = 0; i < 1000; i++) {
			const { open } = block(i * 104729 + 7, (i % LEVELS) * APART + (i % 13) - 6, (i % 11) - 5);
			const seen = new Set([open.indexOf(1)]);
			for (const c of seen) {
				const [x, z] = [c % BLOCK, Math.floor(c / BLOCK)];
				for (const [i, k] of [[x + 1, z], [x - 1, z], [x, z + 1], [x, z - 1]]) if (i >= 0 && k >= 0 && i < BLOCK && k < BLOCK && open[k * BLOCK + i]) seen.add(k * BLOCK + i);
			}
			expect(seen.size).toBe(open.reduce((a, b) => a + b, 0));
		}
	});

	it('keeps a walker out of walls and props, and holds only what is near them', () => {
		const blocks = new Set<string>();
		let [walls, props, drawn, held] = [0, 0, 0, 0];
		for (const seed of [4, 10]) {
			const w = new Warren(seed);
			const c = new Chambers(w, new MeshBasicMaterial(), new MeshBasicMaterial());
			const me = new Walker(w.start.x, w.start.z, w.footing);
			for (let i = 0; i < 20000; i++) {
				// Left to itself it might never leave the first block.
				if (i && i % 4000 === 0) ({ x: me.x, z: me.z } = w.block(i / 4000, -i / 4000).floor[0]);
				const a = Math.floor(mod(i * 0.013, 4)) * (Math.PI / 2) + Math.sin(i * 0.05);
				const door = w.props(me, 2).find((p) => p.kind === 'door' && !w.swung(p));
				if (door) w.push(door, me);
				me.step(0.05, Math.cos(a), Math.sin(a));
				c.update(me);
				if (!w.open(Math.floor(me.x / CELL), Math.floor(me.z / CELL))) walls++;
				for (const p of w.props(me, 1)) if (p.kind !== 'door') if (me.y < PROPS[p.kind].h && Math.max(Math.abs(me.x - p.x), Math.abs(me.z - p.z)) < PROPS[p.kind].w / 2) props++;
				drawn = Math.max(drawn, c.size);
				held = Math.max(held, w.held);
				blocks.add(`${seed},${Math.floor(me.x / SPAN)},${Math.floor(me.z / SPAN)}`);
			}
		}
		expect([walls, props]).toEqual([0, 0]);
		expect(drawn).toBeLessThanOrEqual(9);
		expect(held).toBeLessThanOrEqual(40);
		expect(blocks.size).toBeGreaterThanOrEqual(10);
	});

	it('stands foes clear of walls, props and the start, in the same order each time', () => {
		let [tight, close, all] = [0, 0, 0];
		for (let seed = 0; seed < 60; seed++) {
			const w = new Warren(seed);
			for (let bz = -1; bz <= 1; bz++)
				for (let bx = -1; bx <= 1; bx++) {
					const { foes } = w.block(bx, bz);
					expect(block(seed, bx, bz).foes).toEqual(foes);
					for (const f of foes) {
						all++;
						const at = { ...f };
						// Alone in a fresh warren, so the blocks beside it are not made yet.
						new Warren(seed).footing.collide(at, 0.6);
						if (at.x !== f.x || at.z !== f.z) tight++;
						if (Math.hypot(f.x - w.start.x, f.z - w.start.z) < PEACE) close++;
					}
				}
		}
		expect(all).toBeGreaterThan(100);
		expect([tight, close]).toEqual([0, 0]);
	});

	it('has at most one block laid out a frame as someone walks, and none of them twice', () => {
		const warren = new Warren(4);
		const { blocks } = warren as unknown as { blocks: Map<string, unknown> };
		const laid: string[] = [];
		const set = blocks.set.bind(blocks);
		blocks.set = (k, b) => (laid.push(k), set(k, b));
		const look = new MeshBasicMaterial();
		const chambers = new Chambers(warren, look, look);
		const at = { ...warren.start };
		for (let i = 0; i < 60; i++) chambers.update(at);
		const before = laid.length;
		for (let i = 0; i < 900; i++) {
			const had = laid.length;
			at.z += 4 / 60;
			chambers.update(at);
			expect(laid.length - had).toBeLessThanOrEqual(1);
		}
		expect(laid.length).toBeGreaterThan(before);
		expect(new Set(laid).size).toBe(laid.length);
	});

	it('shuts a way until its door is pushed or broken, whichever side it is met from', () => {
		let met = 0;
		for (let seed = 0; seed < 30; seed++) {
			const w = new Warren(seed);
			for (const p of w.block(0, 0).props) {
				if (p.kind !== 'door') continue;
				for (const side of [-1, 1]) {
					met++;
					const from = { x: p.x + (p.turned ? side * 0.9 : 0), z: p.z + (p.turned ? 0 : side * 0.9) };
					const through = () => {
						const me = new Walker(from.x, from.z, w.footing);
						for (let i = 0; i < 12; i++) me.step(0.05, p.turned ? -side : 0, p.turned ? 0 : -side);
						return (p.turned ? me.x - p.x : me.z - p.z) * side < 0;
					};
					expect(through()).toBe(false);
					expect(w.ahead(from, p.turned ? (side * Math.PI) / 2 : side > 0 ? 0 : Math.PI, 2.2, 'door')?.id).toBe(p.id);
					w.push(p, from);
					expect(w.swung(p)).toBe(-side);
					expect(through()).toBe(true);
					w.push(p, p);
					expect(w.swung(p)).toBe(-side);
					w.push(p, from);
					expect(through()).toBe(false);
				}
				while (!w.smash(p));
				expect(w.props(p, 0.1)).toEqual([]);
			}
		}
		expect(met).toBeGreaterThan(60);
	});

	it('stops what flies at shut doors, their frames and props, until they open or break', () => {
		const met = { door: 0, other: 0 };
		for (let seed = 0; seed < 45; seed++) {
			const w = new Warren(seed);
			const gone: { lo: Vector3; hi: Vector3 }[] = [];
			w.gone = (box) => gone.push(box);
			for (const p of w.block(0, 0).props) {
				const h = PROPS[p.kind].h * (p.kind === 'painting' ? scaled(p.which!) : 1);
				const over = new Vector3(p.x, h / 2, p.z);
				if (p.kind === 'door') {
					met.door++;
					const off = p.turned ? new Vector3(1, 0, 0.3) : new Vector3(0.3, 0, 1);
					const [a, b] = [over.clone().add(off), over.clone().sub(off)];
					const face = w.footing.struck(a, b)!;
					expect(face.normal.dot(off)).toBeGreaterThan(0);
					expect(face.at.distanceTo(over)).toBeLessThan(0.1);
					for (const k of ['x', 'y', 'z'] as const) expect(face.at[k] >= face.lo[k] - 1e-6 && face.at[k] <= face.hi[k] + 1e-6).toBe(true);
					w.push(p, a);
					expect(w.footing.struck(a, b)).toBe(null);
					expect(gone.pop()!.lo.y).toBe(0);
					const [c, d] = [a, b].map((q) => q.clone().setY(3));
					expect(w.footing.struck(c, d)).not.toBe(null);
				} else {
					met.other++;
					// From above, where no wall or other prop can be in the way.
					const [a, b] = [over.clone().setY(3.3), over.clone().setY(0.01)];
					if (p.kind === 'wall' || !PROPS[p.kind].blows) continue;
					expect(w.footing.struck(a, b)!.at.y).toBeCloseTo((p.y ?? 0) + h);
					while (!w.smash(p));
					// An altar stays under its candles.
					expect(w.footing.struck(a, b)?.of?.id).toBe(w.block(0, 0).props.find((q) => q.id === p.on && q.kind === 'altar')?.id);
					expect(gone.pop()!.hi.y).toBeCloseTo((p.y ?? 0) + h);
				}
			}
		}
		expect(met.door).toBeGreaterThan(60);
		expect(met.other).toBeGreaterThan(60);
	});

	it('keeps what was broken broken, after going away and back', () => {
		const w = new Warren(5);
		const at = w.block(0, 0).props.find((p) => p.kind === 'crate' || p.kind === 'barrel' || p.kind === 'chest')!;
		const blows = PROPS[at.kind].blows;
		expect(Array.from({ length: blows + 1 }, () => w.smash(at))).toEqual(Array.from({ length: blows + 1 }, (_, i) => i === blows - 1));
		w.forget({ x: 9000, z: 9000 });
		const again = w.block(0, 0).props.find((p) => p.id === at.id)!;
		expect(again).not.toBe(at);
		expect(w.standing(again)).toBe(false);
		expect(w.props(at, 0.1)).toEqual([]);
	});

	it('has a great hall beside the start, with nothing in the middle of it', () => {
		for (let seed = 0; seed < 300; seed++) {
			const w = new Warren(seed);
			expect(w.block(0, 0).hall).toBeUndefined();
			const beside = [[0, -1], [1, 0], [0, 1], [-1, 0]].filter(([x, z]) => w.block(x, z).hall);
			expect(beside.length).toBe(1);
			const [bx, bz] = beside[0];
			const { hall, props, foes } = w.block(bx, bz);
			const { lo, hi } = hall!;
			expect(hi.x - lo.x).toBeCloseTo(CELL * 9, 6);
			for (let x = lo.x + CELL / 2; x < hi.x; x += CELL) for (let z = lo.z + CELL / 2; z < hi.z; z += CELL) expect(w.open(Math.floor(x / CELL), Math.floor(z / CELL))).toBe(true);
			const within = (p: { x: number; z: number }) => p.x > lo.x + CELL && p.x < hi.x - CELL && p.z > lo.z + CELL && p.z < hi.z - CELL;
			expect([...props, ...foes].filter(within)).toEqual([]);
			expect(props.some((p) => p.rich && p.x > lo.x && p.x < hi.x && p.z > lo.z && p.z < hi.z)).toBe(true);
		}
	});

	it('is built a part at a time where nobody can see yet, and comes out the same', () => {
		const look = new MeshBasicMaterial();
		const walls = (c: Chambers) => c.group.children.filter((m) => m instanceof Mesh && m.geometry.getAttribute('position').count > 5000).map((m) => [...(m as Mesh).geometry.getAttribute('position').array].join()).sort();
		for (const seed of [1, 2]) {
			const [w, v] = [new Warren(seed), new Warren(seed)];
			const [whole, slow] = [new Chambers(w, look, look), new Chambers(v, look, look)];
			const at = { x: SPAN / 2, z: SPAN / 2 };
			whole.update(at, Infinity);
			let [frames, most] = [0, 0];
			for (let was = -1; slow.size < whole.size && frames < 200; frames++) {
				was = slow.size;
				slow.update(at);
				most = Math.max(most, slow.size - was);
			}
			expect(most).toBe(1);
			expect(frames).toBeGreaterThan(whole.size);
			expect(walls(slow)).toEqual(walls(whole));
		}
	});

	it('guards every hall but the first, and can start at the door of one, looking in', () => {
		let guarded = 0;
		for (let seed = 0; seed < 60; seed++) {
			const beside = new Warren(seed);
			for (const [x, z] of [[0, -1], [1, 0], [0, 1], [-1, 0]]) expect(beside.block(x, z).heaps.some((h) => h.guard)).toBe(false);
			const w = new Warren(seed, null, true);
			const [hall] = w.halls(w.start, SPAN).filter(({ lo, hi }) => w.start.x > lo.x - CELL * 2 && w.start.x < hi.x + CELL * 2 && w.start.z > lo.z - CELL * 2 && w.start.z < hi.z + CELL * 2);
			const within = ({ x, z }: { x: number; z: number }) => x > hall.lo.x && x < hall.hi.x && z > hall.lo.z && z < hall.hi.z;
			expect(within(w.start)).toBe(false);
			expect(within({ x: w.start.x - Math.sin(w.outlook) * CELL * 2, z: w.start.z - Math.cos(w.outlook) * CELL * 2 })).toBe(true);
			const at = { ...w.start };
			w.footing.collide(at, 0.3);
			expect(at).toEqual(w.start);
			const [bx, bz] = hall.id.split(',').map(Number);
			const guards = w.block(bx, bz).heaps.filter((h) => h.guard);
			expect(guards).toHaveLength(2);
			for (const g of guards) {
				expect(within(g)).toBe(true);
				for (const p of w.block(bx, bz).props) expect(Math.hypot(p.x - g.x, p.z - g.z)).toBeGreaterThan(1.2);
			}
			guarded++;
		}
		expect(guarded).toBe(60);
	});

	it('hides vaults that nobody can walk into or see until the wall is broken', () => {
		let hidden = 0;
		for (const [seed, bx, bz] of PLACES.slice(0, 300)) {
			const w = new Warren(seed);
			const made = w.block(bx, bz);
			const wall = made.props.find((p) => p.kind === 'wall');
			if (!wall) continue;
			hidden++;
			const chest = made.props.filter((p) => p.rich).at(-1)!;
			expect(made.props.filter((p) => p.kind === 'wall').length).toBe(1);
			/** Every cell anyone can walk to from the chest, past standing walls or not. */
			const walk = () => {
				const plugs = new Set(w.props(wall, 1).filter((p) => p.kind === 'wall').map((p) => `${Math.floor(p.x / CELL)},${Math.floor(p.z / CELL)}`));
				const seen = new Set([`${Math.floor(chest.x / CELL)},${Math.floor(chest.z / CELL)}`]);
				for (const c of seen) {
					if (seen.size > 12) break;
					const [x, z] = c.split(',').map(Number);
					for (const [dx, dz] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) if (w.open(x + dx, z + dz) && !plugs.has(`${x + dx},${z + dz}`)) seen.add(`${x + dx},${z + dz}`);
				}
				return seen.size;
			};
			expect(walk()).toBeLessThanOrEqual(3);
			const out = made.floor.reduce((a, b) => (Math.hypot(b.x - wall.x, b.z - wall.z) < Math.hypot(a.x - wall.x, a.z - wall.z) ? b : a));
			const inn = { x: wall.x * 2 - out.x, z: wall.z * 2 - out.z };
			const [from, to] = [new Vector3(out.x, 1.5, out.z), new Vector3(inn.x, 1.5, inn.z)];
			expect(w.footing.struck(from, to)).not.toBeNull();
			for (let i = 1; i < PROPS.wall.blows; i++) expect(w.smash(wall)).toBe(false);
			expect(w.smash(wall)).toBe(true);
			expect(w.footing.struck(from, to)).toBeNull();
			expect(walk()).toBeGreaterThan(3);
			const me = new Walker(out.x, out.z, w.footing);
			for (let i = 0; i < 150; i++) me.step(1 / 60, Math.sign(Math.round(inn.x - out.x)), Math.sign(Math.round(inn.z - out.z)));
			expect(Math.hypot(me.x - out.x, me.z - out.z)).toBeGreaterThan(CELL * 1.4);
		}
		expect(hidden).toBeGreaterThan(120);
	});

	it('lays a block out the same but for what is hidden', () => {
		for (const [seed, bx, bz] of PLACES.slice(0, 100)) {
			const { props } = block(seed, bx, bz);
			const at = props.findIndex((p) => p.kind === 'wall');
			if (at >= 0) expect(props.slice(at).map((p) => p.kind).filter((k) => !['vase', 'table', 'stool', 'shelf', 'crate', 'barrel', 'jug', 'candle', 'bottle', 'painting', 'bunk', 'bench', 'slab', 'rope'].includes(k))).toEqual(['wall', 'chest']);
		}
	});

	it('has shrines without foes, whose fire burns until it is used', () => {
		let shrines = 0;
		for (const [seed, bx, bz] of PLACES.slice(0, 300)) {
			const w = new Warren(seed);
			const made = w.block(bx, bz);
			const altars = made.props.filter((p) => p.kind === 'altar');
			expect(altars.length).toBeLessThanOrEqual(1);
			for (const p of altars) for (const q of made.props) if (p !== q && q.on !== p.id) expect(Math.hypot(p.x - q.x, p.z - q.z)).toBeGreaterThan(0.75);
			if (!altars.length) continue;
			shrines++;
			const [altar] = altars;
			expect(w.smash(altar)).toBe(false);
			const lit = () => w.torches(altar).filter((t) => t.altar === altar.id).length;
			expect(lit()).toBe(1);
			w.spend(altar);
			expect(lit()).toBe(0);
			w.forget({ x: 9e4, z: 9e4 });
			expect(lit()).toBe(0);
		}
		expect(shrines).toBeGreaterThan(30);
	});

	it('stands vases in corners, where there is room round them', () => {
		let [vases, blocks] = [0, 0];
		for (const [seed, bx, bz] of PLACES.slice(0, 200)) {
			const { props } = block(seed, bx, bz);
			blocks++;
			for (const p of props) {
				if (p.kind !== 'vase') continue;
				vases++;
				for (const q of props) if (p !== q && q.kind !== 'painting') expect(Math.hypot(p.x - q.x, p.z - q.z)).toBeGreaterThan(1.1);
			}
		}
		expect(vases / blocks).toBeGreaterThan(1);
		expect(vases / blocks).toBeLessThan(6);
	});

	it('stands a jug on every table, for what flies to meet and nobody to walk into', () => {
		let jugs = 0;
		for (const [seed, bx, bz] of PLACES.slice(0, 100)) {
			const w = new Warren(seed);
			for (const table of w.block(bx, bz).props.filter((p) => p.kind === 'table')) {
				const [jug, ...more] = w.upon(table);
				expect(more.map((p) => p.kind).filter((k) => k !== 'bottle')).toEqual(['candle']);
				const { lo, hi } = { lo: table.turned ? [table.x, table.z - 0.75] : [table.x - 0.75, table.z], hi: table.turned ? [table.x, table.z + 0.75] : [table.x + 0.75, table.z] };
				expect(jug.x).toBeGreaterThan(lo[0] - 0.3);
				expect(jug.z).toBeGreaterThan(lo[1] - 0.3);
				expect(jug.x).toBeLessThan(hi[0] + 0.3);
				expect(jug.z).toBeLessThan(hi[1] + 0.3);
				expect(w.footing.struck(new Vector3(jug.x, 1.5, jug.z), new Vector3(jug.x, 0.1, jug.z))!.of).toBe(jug);
				expect(w.footing.ground({ x: jug.x, z: jug.z }, 0.2, 2)).toBe(PROPS.table.h);
				jugs++;
			}
		}
		expect(jugs).toBeGreaterThan(50);
	});

	it('leaves a way past all that stands in it to every floor', () => {
		const STEP = 0.2;
		for (const [seed, bx, bz] of PLACES.slice(0, 60)) {
			const w = new Warren(seed);
			const { floor, props, fixtures = [] } = w.block(bx, bz);
			for (const p of props) if (p.kind === 'door') while (!w.smash(p));
			const free = (i: number, j: number) => {
				const at = { x: i * STEP, z: j * STEP };
				if (Math.floor(at.x / SPAN) !== bx || Math.floor(at.z / SPAN) !== bz) return false;
				const was = { ...at };
				w.footing.collide(at, 0.3);
				return Math.hypot(at.x - was.x, at.z - was.z) < 0.02;
			};
			const key = (i: number, j: number) => `${i},${j}`;
			const reached = (from: { x: number; z: number }) => {
				const queue = [[Math.round(from.x / STEP), Math.round(from.z / STEP)]];
				const seen = new Set([key(queue[0][0], queue[0][1])]);
				for (const [i, j] of queue)
					for (const [a, b] of [[i + 1, j], [i - 1, j], [i, j + 1], [i, j - 1]]) {
						if (seen.has(key(a, b)) || !free(a, b)) continue;
						seen.add(key(a, b));
						queue.push([a, b]);
					}
				return seen;
			};
			for (const f of fixtures.filter((f) => f.works)) {
				const gate = fixtures.find((g) => g.id === f.works![0])!;
				const [o, to] = [out(f), out(gate)];
				const shut = reached({ x: gate.x + to.x * CELL, z: gate.z + to.z * CELL });
				const spots = [1, 1.2, 1.4].map((d) => key(Math.round((f.x + o.x * d) / STEP), Math.round((f.z + o.z * d) / STEP)));
				expect(spots.some((k) => shut.has(k)), f.id).toBe(true);
				w.worked.add(gate.id);
			}
			const seen = reached(floor[0]);
			expect(floor.filter((f) => !seen.has(key(Math.round(f.x / STEP), Math.round(f.z / STEP))))).toEqual([]);
		}
	});

	it('furnishes a room for one purpose, and stands nothing in a wall', () => {
		let stacks = 0;
		for (const [seed, bx, bz] of PLACES.slice(0, 300)) {
			const w = new Warren(seed);
			const { props } = w.block(bx, bz);
			for (const p of props.filter((q) => q.kind === 'crate' || q.kind === 'barrel')) {
				const half = PROPS[p.kind].w / 2;
				for (const [x, z] of [[half, half], [half, -half], [-half, half], [-half, -half]]) expect(w.open(Math.floor((p.x + x) / CELL), Math.floor((p.z + z) / CELL))).toBe(true);
				if (props.some((q) => q !== p && (q.kind === 'crate' || q.kind === 'barrel') && Math.hypot(p.x - q.x, p.z - q.z) < 0.9)) stacks++;
			}
		}
		expect(stacks).toBeGreaterThan(300);
	});

	it('stands tables and shelves along the walls of rooms, with a way past them', () => {
		let [tables, shelves] = [0, 0];
		for (const [seed, bx, bz] of PLACES.slice(0, 200)) {
			const w = new Warren(seed);
			const { floor, props } = w.block(bx, bz);
			for (const p of props) {
				if (p.kind !== 'table' && p.kind !== 'shelf') continue;
				if (p.kind === 'table') tables++;
				else shelves++;
				for (const q of props) if (p !== q && q.kind !== 'stool' && q.kind !== 'painting' && q.on !== p.id) expect(Math.hypot(p.x - q.x, p.z - q.z)).toBeGreaterThan(1.1);
				const middle = floor.find((f) => Math.hypot(f.x - p.x, f.z - p.z) < CELL / 2)!;
				const at = { ...middle };
				w.footing.collide(at, 0.3);
				expect(at).toEqual(middle);
				// Long along the wall, not out from it.
				expect(p.turned ? p.z : p.x).toBe(p.turned ? middle.z : middle.x);
			}
		}
		expect(tables).toBeGreaterThan(100);
		expect(shelves).toBeGreaterThan(60);
	});
});

function mod(a: number, b: number): number {
	return ((a % b) + b) % b;
}
