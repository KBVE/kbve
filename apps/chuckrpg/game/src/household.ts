import { BufferAttribute, BufferGeometry, Matrix3, Matrix4, Quaternion, Vector3 } from 'three';
import { barrel, BOOKS, shelf, stool, table, vase } from './joinery';
import { lathe } from './lathe';
import { battered } from './parts';
import { PROPS } from './props';
import { BED, bed, bench, flat } from './quarters';
import { Builder, Tile } from './room';
import type { Stand } from './valley';

/** What a house of the village is furnished with, of what the dungeon has. */
export type Kind = 'table' | 'stool' | 'bench' | 'bed' | 'chest' | 'barrel' | 'shelf' | 'jug' | 'rug';
/** One piece where the template had its like: its foot's middle in the house, the way its length runs, and how much of the open air it sees. */
export type Good = [kind: Kind, x: number, y: number, z: number, yaw: number, open: number];

/** What a house's plan has within it. */
export const goods = (plan: { goods?: unknown }): Good[] => (plan.goods ?? []) as Good[];

/** How long, wide and high each stands in the way, its length along its own x; nothing for what is walked over or stands on another. */
export const ROOM: Record<Kind, { long: number; w: number; h: number } | null> = {
	table: { long: PROPS.table.long!, w: PROPS.table.w, h: PROPS.table.h },
	stool: { long: PROPS.stool.w, w: PROPS.stool.w, h: PROPS.stool.h },
	bench: { long: PROPS.bench.long!, w: PROPS.bench.w, h: PROPS.bench.h },
	bed: { long: PROPS.bunk.long!, w: PROPS.bunk.w, h: BED.lies },
	chest: { long: PROPS.chest.w, w: PROPS.chest.w, h: PROPS.chest.h },
	barrel: { long: PROPS.barrel.w, w: PROPS.barrel.w, h: PROPS.barrel.h },
	shelf: { long: PROPS.shelf.long!, w: PROPS.shelf.w, h: PROPS.shelf.h },
	jug: null,
	rug: null,
};

/** Whether `x`, `z` is under a piece. */
function under([kind, gx, , gz, yaw]: Good, x: number, z: number, more = 0): boolean {
	const g = ROOM[kind];
	if (!g) return false;
	const [dx, dz] = [x - gx, z - gz];
	const [c, s] = [Math.cos(yaw), Math.sin(yaw)];
	return Math.abs(dx * c - dz * s) <= g.long / 2 + more && Math.abs(dx * s + dz * c) <= g.w / 2 + more;
}

/** Points over a piece's foot, its corners, the middles of its sides and its own middle. */
function foot([kind, x, , z, yaw]: Good): [number, number][] {
	const { long, w } = ROOM[kind]!;
	const [c, s] = [Math.cos(yaw), Math.sin(yaw)];
	return [-1, 0, 1].flatMap((i) => [-1, 0, 1].map((k): [number, number] => [x + ((i * long) / 2) * c + ((k * w) / 2) * s, z - ((i * long) / 2) * s + ((k * w) / 2) * c]));
}
/** Whether two pieces stand in each other, the one's foot under the other or over it. */
function meet(a: Good, b: Good): boolean {
	const [ha, hb] = [ROOM[a[0]]!.h, ROOM[b[0]]!.h];
	if (a[2] >= b[2] + hb || b[2] >= a[2] + ha) return false;
	return foot(a).some(([x, z]) => under(b, x, z, -0.02)) || foot(b).some(([x, z]) => under(a, x, z, -0.02));
}
/** How far a piece is moved off a larger one it stands in, at most, in metres, and by how much at a time. */
const SHOVE = [1, 0.05];

/** Where each of `goods` is to be laid, or nothing where it is left out: none in another, the smaller moved off the larger, or left out where it has no room; a jug on whatever it was set on, or on the floor, and none left in the air. */
export function settled(goods: readonly Good[]): (Good | null)[] {
	const size = (g: Good) => (ROOM[g[0]] ? ROOM[g[0]]!.long * ROOM[g[0]]!.w : 0);
	const out: (Good | null)[] = goods.map(() => null);
	const stood: Good[] = [];
	const order = goods.map((_, i) => i).filter((i) => ROOM[goods[i][0]]);
	for (const i of order.sort((a, b) => size(goods[b]) - size(goods[a]))) {
		const g = goods[i];
		const by = stood.find((o) => meet(g, o));
		if (!by) {
			stood.push((out[i] = g));
			continue;
		}
		const [dx, dz] = [g[1] - by[1], g[3] - by[3]];
		const far = Math.hypot(dx, dz) || 1;
		for (let d = SHOVE[1]; d <= SHOVE[0]; d += SHOVE[1]) {
			const moved: Good = [g[0], g[1] + (dx / far) * d, g[2], g[3] + (dz / far) * d, g[4], g[5]];
			if (stood.some((o) => meet(moved, o))) continue;
			stood.push((out[i] = moved));
			break;
		}
	}
	goods.forEach((g, i) => {
		if (g[0] === 'rug') out[i] = g;
		if (g[0] !== 'jug') return;
		const on = stood.find((o) => o[0] !== 'shelf' && under(o, g[1], g[3], -0.05));
		if (on) out[i] = [g[0], g[1], on[2] + ROOM[on[0]]!.h, g[3], g[4], g[5]];
		else if (g[2] < 0.1) out[i] = g;
	});
	return out;
}
export const laid = (goods: readonly Good[]): Good[] => settled(goods).filter((g): g is Good => !!g);

/** What the template set on one of a house's goods: which, the height of the top it was on, and where its middle was and how far it reaches from it across. */
export type Trinket = { on: number; top: number; x: number; z: number; half: number };
/** How far a thing `set` on one of `goods` is moved to stand on that piece where it is `laid` now, kept on its top; or nothing where the piece is not. */
export function carried(goods: readonly Good[], laid: readonly (Good | null)[], { on, top, x, z, half }: Trinket): [number, number, number] | null {
	const [was, now] = [goods[on], laid[on]];
	const room = now && ROOM[now[0]];
	if (!was || !now || !room) return null;
	const [c, s] = [Math.cos(now[4]), Math.sin(now[4])];
	const [dx, dz] = [x - was[1], z - was[3]];
	const keep = (v: number, along: number) => Math.max(-Math.max(0, along / 2 - half), Math.min(Math.max(0, along / 2 - half), v));
	const [a, b] = [keep(dx * c - dz * s, room.long), keep(dx * s + dz * c, room.w)];
	return [now[1] + a * c + b * s - x, now[2] + room.h - top, now[3] - a * s + b * c - z];
}

/** `plan` with what is within its house stood on as well, as more storeys of it: one over another is in the next. */
export function furnished(plan: Stand, goods: readonly Good[]): Stand {
	const { nx, nz, deep, low, high, cell } = plan;
	const more: Uint8Array[] = [];
	for (const g of laid(goods)) {
		const girth = ROOM[g[0]];
		if (!girth) continue;
		const t = Math.max(0, Math.min(254, Math.round(((g[2] + girth.h - low) / (high - low)) * 254)));
		const cells: number[] = [];
		for (let q = 0; q < nz; q++) for (let p = 0; p < nx; p++) if (under(g, plan.x + (p + 0.5) * cell, plan.z + (q + 0.5) * cell)) cells.push(q * nx + p);
		const into = more.find((layer) => cells.every((k) => layer[k] === 255)) ?? more[more.push(new Uint8Array(nx * nz).fill(255)) - 1];
		for (const k of cells) into[k] = t;
	}
	const tops = new Uint8Array(nx * nz * (deep + more.length));
	tops.set(Uint8Array.from(atob(plan.data), (c) => c.charCodeAt(0)));
	more.forEach((layer, l) => tops.set(layer, nx * nz * (deep + l)));
	let data = '';
	for (const b of tops) data += String.fromCharCode(b);
	return { ...plan, deep: deep + more.length, data: btoa(data) };
}

/** Each kind once, as the dungeon has it. */
let made: Record<Kind, BufferGeometry[]> | null = null;
const shapes = () =>
	(made ??= {
		table: [table()],
		stool: [stool()],
		bench: [bench()],
		bed: [bed()],
		chest: [battered('chest', [])],
		barrel: [barrel()],
		shelf: BOOKS.map(shelf),
		jug: [lathe(new Builder(), { outline: vase(0.085, PROPS.jug.h), round: 7, tile: Tile.clay }).build()],
		rug: [(() => {
			const b = new Builder();
			flat(b, { kind: 'rug', x: 0, z: 0, turn: 0 });
			return b.build();
		})()],
	});

/** All that is within a house as one geometry, each corner with how much of the open air its piece sees. */
export function household(goods: readonly Good[]): BufferGeometry {
	const pieces = laid(goods);
	const all = pieces.map(([kind, x, y, z, yaw]) => {
		const some = shapes()[kind];
		const shape = some[Math.floor(Math.abs(Math.sin(x * 3 + z * 7)) * 997) % some.length];
		// A rug runs along its own z.
		const turn = new Quaternion().setFromAxisAngle(new Vector3(0, 1, 0), yaw + (kind === 'rug' ? Math.PI / 2 : 0));
		return { shape, at: new Matrix4().compose(new Vector3(x, y, z), turn, new Vector3(1, 1, 1)) };
	});
	const count = all.reduce((n, { shape }) => n + shape.getAttribute('position').count, 0);
	const [position, normal, uv, open] = [new Float32Array(count * 3), new Float32Array(count * 3), new Float32Array(count * 2), new Float32Array(count)];
	const index: number[] = [];
	const [v, turn] = [new Vector3(), new Matrix3()];
	let first = 0;
	all.forEach(({ shape, at }, k) => {
		turn.getNormalMatrix(at);
		const [p, n, t] = ['position', 'normal', 'uv'].map((name) => shape.getAttribute(name));
		for (let i = 0; i < p.count; i++) {
			v.fromBufferAttribute(p, i).applyMatrix4(at).toArray(position, (first + i) * 3);
			v.fromBufferAttribute(n, i).applyMatrix3(turn).normalize().toArray(normal, (first + i) * 3);
			uv.set([t.getX(i), t.getY(i)], (first + i) * 2);
		}
		open.fill(pieces[k][5], first, first + p.count);
		const own = shape.getIndex();
		for (let i = 0; i < (own ? own.count : p.count); i++) index.push(first + (own ? own.getX(i) : i));
		first += p.count;
	});
	return new BufferGeometry()
		.setAttribute('position', new BufferAttribute(position, 3))
		.setAttribute('normal', new BufferAttribute(normal, 3))
		.setAttribute('uv', new BufferAttribute(uv, 2))
		.setAttribute('aOpen', new BufferAttribute(open, 1))
		.setIndex(index);
}
