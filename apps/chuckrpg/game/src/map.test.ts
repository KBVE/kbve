import { expect, test } from 'vitest';
import { CELL } from './dungeon';
import { nearer, pan, spot, ZOOMS, type Lens } from './map';
import { PLACES, finds, known } from './places';
import { FIRST, SHEET, WIDE, resheeted, survey, type Leaf } from './sheet';
import { HEIGHTS } from './relief';
import { SIGNS, WIDE as ART, texels } from './signs';
import { HAMLET, height, road } from './valley';
import { arrange, type Shows } from './marking';
import { pin } from './systems/chart';
import { Trod } from './trod';
import { Cell, HELD, Walked } from './walked';
import { Warren } from './warren';

test('north is up while the compass is not turned, and what the compass has ahead is up when it is', () => {
	const lens: Lens = { x: 10, z: 20, zoom: 2, north: 0 };
	expect(spot(lens, { x: 13, z: 16 }, 200, 100)).toEqual({ x: 106, y: 42 });
	for (const north of [0.7, Math.PI / 2, -2]) {
		// Whoever faces the compass's north looks along a yaw of `-north`.
		const at = spot({ ...lens, north }, { x: 10 + Math.sin(north) * 5, z: 20 - Math.cos(north) * 5 }, 200, 100);
		expect(at.x).toBeCloseTo(100, 6);
		expect(at.y).toBeCloseTo(40, 6);
	}
});

test('the map goes the way it is moved, and no nearer or further than it may', () => {
	const lens: Lens = { x: 0, z: 0, zoom: 2, north: 0.8 };
	const mark = { x: 0, z: 0 };
	pan(lens, 30, -10);
	const { x, y } = spot(lens, mark, 200, 100);
	expect(x).toBeCloseTo(70, 6);
	expect(y).toBeCloseTo(60, 6);
	for (let i = 0; i < 99; i++) nearer(lens, 2);
	expect(lens.zoom).toBe(ZOOMS.most);
	for (let i = 0; i < 99; i++) nearer(lens, 0.5);
	expect(lens.zoom).toBe(ZOOMS.least);
});

test('no sign lies over another, one that went aside says what it is for, and horses that stand together are one', () => {
	const lens: Lens = { x: 0, z: 0, zoom: 1, north: 0 };
	const shows: Shows[] = [
		{ sign: 'pin', x: 0, z: 0, stays: true },
		{ sign: 'altar', x: 2, z: 1, name: 'Altar' },
		{ sign: 'barrow', x: -3, z: 2, name: 'Barrow' },
		{ sign: 'toll', x: 1, z: 4, name: 'Tollhouse' },
		...[60, 63, 66].map((x): Shows => ({ sign: 'horse', x, z: 60, herds: true })),
		{ sign: 'ore', x: 5000, z: 0 },
	];
	const { marks, names } = arrange(shows, lens, 400, 300);
	expect(marks.map((m) => m.sign)).toEqual(['pin', 'altar', 'barrow', 'toll', 'horse']);
	expect(marks[0]).toMatchObject({ x: 200, y: 150 });
	marks.forEach((a, i) => marks.slice(i + 1).forEach((b) => expect(Math.max(Math.abs(a.x - b.x), Math.abs(a.y - b.y))).toBeGreaterThanOrEqual(20)));
	expect(marks[1]).toMatchObject({ fromX: 202, fromY: 151 });
	expect(names.map((n) => n.text)).toEqual(['Altar', 'Barrow', 'Tollhouse', '3']);
	const [altar, barrow] = names;
	expect(Math.abs(altar.x - barrow.x) > 38 || Math.abs(altar.y - barrow.y) >= 14).toBe(true);
});

test('a pin goes in the middle of the map, and out again there', () => {
	const game: Parameters<typeof pin>[0] = { map: { x: 40, z: -90, zoom: 2, north: 0 }, pins: {}, outside: true };
	pin(game);
	expect(game.pins).toEqual({ valley: { x: 40, z: -90 } });
	pin({ ...game, map: { ...game.map!, x: 60 } });
	expect(game.pins.valley).toEqual({ x: 60, z: -90 });
	pin({ ...game, outside: false });
	expect(Object.keys(game.pins)).toHaveLength(2);
	pin({ ...game, map: { ...game.map!, x: 63 } });
	expect(game.pins.valley).toBeUndefined();
});

test('the first valley is known, the second only once someone has been there, and that is kept', () => {
	const trod = new Trod();
	const beyond = { x: road(-560), z: -560 };
	for (const h of HAMLET) expect(trod.knows(h.block)).toBe(h.z > -100);
	expect(trod.knows(beyond)).toBe(false);
	const { version } = trod;
	trod.see({ x: 0, z: 0 });
	expect(trod.version).toBe(version);
	trod.see(beyond);
	expect(trod.knows(beyond)).toBe(true);
	expect(trod.version).toBeGreaterThan(version);
	expect(new Trod(trod.kept).data).toEqual(trod.data);
	expect(new Trod('not one').data).toEqual(new Trod().data);
	trod.see({ x: 9000, z: 9000 });
	expect(trod.knows({ x: 9000, z: 9000 })).toBe(false);
});

test('every sign is as large as the rest', () => {
	for (const sign of SIGNS) expect(texels(sign), sign).toHaveLength(ART * ART);
});

test('places are on the first sheets, each once, and the den is not known until it is found', () => {
	expect(new Set(PLACES.map((p) => p.id)).size).toBe(PLACES.length);
	const on = ({ n, cell }: Leaf, p: { x: number; z: number }) => Math.max(Math.abs(p.x - FIRST.x), Math.abs(p.z - FIRST.z)) < (n / 2) * cell;
	for (const h of HAMLET) expect(on(h.z < 0 ? WIDE : SHEET, h.block)).toBe(true);
	for (const p of PLACES) expect(on(p.sign === 'peak' || Math.abs(p.z) > 200 ? WIDE : SHEET, p), p.id).toBe(true);
	const den = PLACES.find((p) => p.id === 'den')!;
	const found = new Set<string>();
	expect(known(den, found)).toBe(false);
	expect(finds(den, found)).toContain(den);
	found.add('den');
	expect(known(den, found)).toBe(true);
	expect(finds(den, found)).not.toContain(den);
	expect(resheeted(FIRST, den)).toBeNull();
	expect(resheeted(FIRST, { x: 0, z: 300 })).toEqual({ x: 0, z: 320 });
});

test('the sheet has the ground as it lies, the road and the woods', () => {
	const { data } = survey(FIRST);
	const at = (x: number, z: number) => (Math.round((z - FIRST.z) / SHEET.cell + SHEET.n / 2) * SHEET.n + Math.round((x - FIRST.x) / SHEET.cell) + SHEET.n / 2) * 4;
	expect(data[at(40, 20)]).toBeCloseTo(height(40, 20), 4);
	expect(data[at(road(20), 20) + 1]).toBeLessThan(1.5);
	expect(data[at(road(20), 20) + 2]).toBe(0);
	expect(data.filter((v, i) => i % 4 === 2 && v > 0.5).length).toBeGreaterThan(500);
});

test('the wide sheet has the mountains, and woods where trees are planted and none on their tops', () => {
	const { data } = survey(FIRST, WIDE);
	const at = (x: number, z: number) => (Math.round((z - FIRST.z) / WIDE.cell + WIDE.n / 2) * WIDE.n + Math.round((x - FIRST.x) / WIDE.cell) + WIDE.n / 2) * 4;
	expect(data[at(540, -66)]).toBeGreaterThan(HEIGHTS.snow[1]);
	expect(data[at(540, -66) + 2]).toBe(0);
	expect(data.filter((v, i) => i % 4 === 2 && v > 0.5).length).toBeGreaterThan(1000);
});

test('what the player has seen is kept, and nothing behind a shut door or in the rock is', () => {
	const warren = new Warren(7);
	const walked = new Walked();
	const { start } = warren;
	walked.see(warren, start);
	const [x, z] = [Math.floor(start.x / CELL), Math.floor(start.z / CELL)];
	expect(walked.at(x, z)).not.toBe(Cell.unseen);
	let seen = 0;
	for (let j = -20; j <= 20; j++)
		for (let i = -20; i <= 20; i++) {
			const is = walked.at(x + i, z + j);
			if (is === Cell.unseen) continue;
			seen++;
			expect(warren.open(x + i, z + j)).toBe(true);
			expect(Math.abs(i) + Math.abs(j)).toBeLessThanOrEqual(8);
		}
	expect(seen).toBeGreaterThan(5);
	expect([...walked.signs.values()].map((s) => s.sign)).toContain('out');

	const door = warren.props(start, 60).find((p) => p.kind === 'door')!;
	const [dx, dz] = [Math.floor(door.x / CELL), Math.floor(door.z / CELL)];
	const [ox, oz] = door.turned ? [1, 0] : [0, 1];
	const by = new Walked();
	const before = { x: (dx - ox + 0.5) * CELL, z: (dz - oz + 0.5) * CELL };
	by.see(warren, before);
	expect(by.at(dx, dz)).toBe(Cell.door);
	expect([Cell.unseen, Cell.beyond]).toContain(by.at(dx + ox, dz + oz));
	warren.push(door, before);
	by.see(warren, before);
	expect(by.at(dx + ox, dz + oz)).not.toBe(Cell.beyond);

	const again = new Walked(JSON.parse(JSON.stringify(walked.kept)));
	expect(again.kept).toEqual(walked.kept);
	const into = new Float32Array(HELD * HELD * 4);
	const from = again.sheet(start, into);
	expect(into[((z - from.z) * HELD + x - from.x) * 4]).toBe(walked.at(x, z));
});
