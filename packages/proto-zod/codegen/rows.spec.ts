import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { ItemSchema } from '../src/itemdb-schema.ts';
import { WorldObjectDefSchema, ZoneSchema } from '../src/mapdb-schema.ts';
import { NpcSchema } from '../src/npcdb-schema.ts';
import { GAMES, interfaces, read, rows, rust } from './rows.ts';

const root = resolve(import.meta.dirname, '../../..');

describe('rows', () => {
	it.each([['itemdb', ItemSchema], ['npcdb', NpcSchema], ['mapdb', WorldObjectDefSchema]] as const)('reads every row of %s as its schema does', (table, schema) => {
		const all = read(table);
		expect(all.length).toBeGreaterThan(100);
		expect(all.filter((r) => !schema.safeParse(r).success).map((r) => r.ref)).toEqual([]);
	});

	it('reads zones out of the table of maps', () => {
		const all = read('zonedb');
		expect(all.map((r) => r.ref)).toEqual(expect.arrayContaining(['barrow-valley', 'meadow']));
		expect(all.filter((r) => !ZoneSchema.safeParse(r).success).map((r) => r.ref)).toEqual([]);
	});

	it('gives an id and an enum as the row wrote them', () => {
		const potion = read('itemdb').find((r) => r.ref === 'potion');
		expect(potion).toMatchObject({ id: '01KKR7QNRATCW9JB66FKPMYB65', rarity: 'common', use_effects: [{ type: 'heal', amount: 15 }] });
	});

	it('says which row or field is not there', () => {
		expect(() => rows({ itemdb: { nothing: ['name'] } })).toThrow('no row nothing');
		expect(() => rows({ itemdb: { coin: ['use_effects'] } })).toThrow('coin has no use_effects');
	});

	it('writes a message as a type, and says which other it needs', () => {
		expect(interfaces(['kbve.item.v1.HeldItem'])).toContain('export interface HeldItem {\n\titem_ref: string;\n\tcount: number;\n\twear: number;\n\ttier: number;\n\tof_ref?: string;\n}');
		expect(() => interfaces(['kbve.item.v1.WornKept'])).toThrow('needs kbve.item.v1.HeldItem');
		expect(() => interfaces(['kbve.item.v1.Nothing'])).toThrow('not in the descriptor');
	});

	it('writes a number for Rust by its path, and says which is not one', () => {
		expect(rust({ rust: { npcdb: { 'timber-wolf': ['stats.hp', 'stats.move_speed'] } } })).toContain('\npub const TIMBER_WOLF_HP: f32 = 62.0;\npub const TIMBER_WOLF_MOVE_SPEED: f32 = 0.68;\n');
		expect(() => rust({ rust: { npcdb: { nothing: ['stats.hp'] } } })).toThrow('no row nothing');
		expect(() => rust({ rust: { npcdb: { 'timber-wolf': ['name'] } } })).toThrow('no number name');
		expect(() => rust({ rust: { npcdb: { 'timber-wolf': ['nothing.hp'] } } })).toThrow('no number nothing.hp');
	});

	it.each(GAMES)('$out and $rust are what their list makes', (game) => {
		const list = JSON.parse(readFileSync(resolve(root, game.list), 'utf8'));
		expect(readFileSync(resolve(root, game.out), 'utf8')).toBe(rows(list));
		expect(readFileSync(resolve(root, game.rust), 'utf8')).toBe(rust(list));
	});
});
