import { describe, expect, it } from 'vitest';
import { Mesh } from 'three';
import { Cloth, type ClothId, pad } from './cloth';
import { BLOCK, CELL } from './dungeon';
import type { Fixture } from './fixture';
import { bench, bunk, flat, gallery, rope, slab } from './quarters';
import { type Block, girth, type Prop, PROPS } from './props';
import { Builder, TILES, Tile } from './room';
import { Warren } from './warren';

const blocks = [1, 7, 42].flatMap((seed) => {
	const warren = new Warren(seed);
	return Array.from({ length: 81 }, (_, i) => [(i % 9) - 4, Math.floor(i / 9) - 4]).map(([bx, bz]) => ({ warren, made: warren.block(bx, bz) }));
});
const of = (made: Block, ...kinds: Prop['kind'][]) => made.props.filter((p) => kinds.includes(p.kind));
const overlap = (a: Prop, b: Prop) => {
	const [[aw, ad], [bw, bd]] = [girth(a), girth(b)];
	return Math.abs(a.x - b.x) < (aw + bw) / 2 - 0.01 && Math.abs(a.z - b.z) < (ad + bd) / 2 - 0.01;
};

describe('rooms that were lived and worked in', () => {
	it('are found, and all that is in them is on their floor and not in anything else', () => {
		for (const kind of ['bunk', 'slab', 'bench'] as const) expect(blocks.reduce((n, { made }) => n + of(made, kind).length, 0)).toBeGreaterThan(8);
		for (const { warren, made } of blocks)
			for (const p of of(made, 'bunk', 'slab', 'bench')) {
				const [w, d] = girth(p);
				for (const i of [-1, 1]) for (const k of [-1, 1]) expect(warren.open(Math.floor((p.x + (i * w) / 2) / CELL), Math.floor((p.z + (k * d) / 2) / CELL))).toBe(true);
				for (const o of made.props) if (o !== p && !o.on && o.kind !== 'door' && o.kind !== 'wall') expect(overlap(p, o), `${p.id} ${p.kind} in ${o.kind}`).toBe(false);
			}
	});

	it('have their rugs, drains and hooks over floor', () => {
		const flats = blocks.flatMap(({ warren, made }) => (made.flats ?? []).map((f) => ({ warren, f })));
		for (const kind of ['rug', 'drain', 'hook']) expect(flats.some(({ f }) => f.kind === kind)).toBe(true);
		for (const { warren, f } of flats) expect(warren.open(Math.floor(f.x / CELL), Math.floor(f.z / CELL))).toBe(true);
	});
});

describe('what is by a winch', () => {
	it('stands clear of it and of rock, and is left out where there is no room', () => {
		const winch: Fixture = { id: 'w', kind: 'winch', x: 5 * CELL, z: 5.5 * CELL, faces: 1, works: [] };
		const made = (open: boolean) => ({ open: new Uint8Array(BLOCK * BLOCK).fill(+open), props: [], fixtures: [winch] }) as unknown as Block;
		const [free, shut] = [made(true), made(false)];
		for (const block of [free, shut]) gallery({ roll: () => 0, made: block, id: '0,0' }, winch);
		expect(free.props.map((p) => p.kind).sort()).toEqual(['rope', 'stool']);
		for (const p of free.props) expect(Math.abs(p.z - winch.z)).toBeGreaterThan(0.5 + PROPS[p.kind].w / 2);
		expect(shut.props).toEqual([]);
	});
});

describe('what they are made of', () => {
	const within = (g: Mesh['geometry'], kind: 'bunk' | 'bench' | 'slab' | 'rope') => {
		g.computeBoundingBox();
		const { min, max } = g.boundingBox!;
		const { w, h, long = w } = PROPS[kind];
		expect(min.y).toBeGreaterThan(-0.01);
		expect(max.y).toBeLessThan(h + 0.25);
		expect(Math.max(-min.x, max.x)).toBeLessThan(long / 2 + 0.05);
		expect(Math.max(-min.z, max.z)).toBeLessThan(w / 2 + 0.05);
		for (const name of ['position', 'normal', 'uv']) expect([...g.getAttribute(name).array].every(Number.isFinite)).toBe(true);
	};

	it('is as large as what is bumped into', () => {
		within(bunk(), 'bunk');
		within(bench(), 'bench');
		within(slab(), 'slab');
		within(rope(), 'rope');
	});

	it('shows each cloth from its own quarter of the tile alone', () => {
		for (const name of Object.keys(Cloth) as ClothId[]) {
			const uv = pad(new Builder(), [0, 0, 0], [1, 0.2, 0.6], name).build().getAttribute('uv');
			for (let i = 0; i < uv.count; i++) {
				const u = uv.getX(i) * TILES - Tile.cloth;
				expect(u).toBeGreaterThan(Cloth[name][0] / 2 - 0.01);
				expect(u).toBeLessThan(Cloth[name][0] / 2 + 0.51);
				expect(uv.getY(i)).toBeGreaterThan(Cloth[name][1] / 2 - 0.01);
				expect(uv.getY(i)).toBeLessThan(Cloth[name][1] / 2 + 0.51);
			}
		}
	});

	it('keeps a rug on the floor and a hook over heads', () => {
		const at = (kind: 'rug' | 'hook') => {
			const b = new Builder();
			flat(b, { kind, x: 0, z: 0, turn: 0 });
			const g = b.build();
			g.computeBoundingBox();
			return g.boundingBox!;
		};
		expect(at('rug').max.y).toBeLessThan(0.02);
		expect(at('hook').min.y).toBeGreaterThan(1.95);
	});
});
