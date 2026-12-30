import { describe, expect, it, vi } from 'vitest';
import {
	ForgetRequestSchema,
	jsonbSize,
	NoteRequestSchema,
	RecallRequestSchema,
	SupersedeRequestSchema,
} from '../src/memory-schema.ts';

const scope = 'repo:kbve/workspace';
const a = '0193c1c4-0000-7000-8000-000000000001';
const b = '0193c1c4-0000-7000-8000-000000000002';
const raw = (text: string): unknown =>
	(JSON as unknown as { rawJSON(t: string): unknown }).rawJSON(text);
const ok = (s: { safeParse(v: unknown): { success: boolean } }, v: unknown) =>
	s.safeParse(v).success;

describe('a note holds what memory_note accepts', () => {
	it('counts content in characters, 1 to 2000, with no NUL', () => {
		expect(ok(NoteRequestSchema, { scope, content: '😀'.repeat(2000) })).toBe(
			true,
		);
		expect(ok(NoteRequestSchema, { scope, content: '😀'.repeat(2001) })).toBe(
			false,
		);
		expect(ok(NoteRequestSchema, { scope, content: '' })).toBe(false);
		expect(ok(NoteRequestSchema, { scope, content: 'a\u0000b' })).toBe(false);
	});

	it('refuses a bad scope', () => {
		expect(ok(NoteRequestSchema, { scope: 'Repo', content: 'x' })).toBe(false);
		expect(
			ok(NoteRequestSchema, { scope: 'a'.repeat(129), content: 'x' }),
		).toBe(false);
	});

	it('keeps metadata to 4 KiB of jsonb', () => {
		const note = (metadata: unknown) => ({ scope, content: 'x', metadata });
		expect(ok(NoteRequestSchema, note({ source: 'a'.repeat(1000) }))).toBe(
			true,
		);
		expect(ok(NoteRequestSchema, note({ source: 'a'.repeat(4097) }))).toBe(
			false,
		);
		// 4822 bytes as jsonb, though its JSON text is 807.
		expect(ok(NoteRequestSchema, note({ n: Array(400).fill(0) }))).toBe(false);
		expect(ok(NoteRequestSchema, note([1]))).toBe(false);
		expect(ok(NoteRequestSchema, note({ s: 'a\u0000' }))).toBe(false);
		expect(ok(NoteRequestSchema, note({ s: '\\u0000' }))).toBe(true);
	});

	it('takes number-heavy metadata that fits', () => {
		const note = { scope, content: 'x', metadata: { n: Array(200).fill(0) } };
		expect(ok(NoteRequestSchema, note)).toBe(true);
	});

	it('fails metadata that is not JSON instead of throwing', () => {
		const note = { scope, content: 'x', metadata: { n: 1n } };
		expect(() => NoteRequestSchema.safeParse(note)).not.toThrow();
		expect(ok(NoteRequestSchema, note)).toBe(false);
	});

	it('fails metadata that is not plain JSON data instead of throwing', () => {
		const refused = (metadata: unknown) => {
			const note = { scope, content: 'x', metadata };
			expect(() => NoteRequestSchema.safeParse(note)).not.toThrow();
			return !ok(NoteRequestSchema, note);
		};
		expect(refused({ n: raw('0e-64') })).toBe(true);
		expect(refused({ n: raw('1e400') })).toBe(true);
		expect(refused({ toJSON: () => undefined })).toBe(true);
		expect(refused({ d: new Date(0) })).toBe(true);
		expect(refused({ n: Infinity })).toBe(true);
		const cycle: { self?: unknown } = {};
		cycle.self = cycle;
		expect(refused(cycle)).toBe(true);
		const shared = { a: 1 };
		expect(refused({ x: shared, y: shared, z: undefined, toJSON: 'x' })).toBe(
			false,
		);
	});

	it('stops sizing shared subtrees once past the limit', () => {
		let x: unknown = 0;
		for (let i = 0; i < 40; i++) x = [x, x];
		const result = NoteRequestSchema.safeParse({
			scope,
			content: 'x',
			metadata: { x },
		});
		expect(result.success).toBe(false);
		expect(result.error?.issues[0].message).toBe(
			'metadata must be at most 4 KiB as jsonb',
		);
	});

	it('stops before encoding keys or strings that cannot fit', () => {
		const encode = vi.spyOn(TextEncoder.prototype, 'encode');
		try {
			const wide = Object.fromEntries(
				Array.from({ length: 100000 }, (_, i) => ['key' + i, null]),
			);
			expect(jsonbSize(wide, 4096)).toBeGreaterThan(4096);
			expect(jsonbSize({ s: 'x'.repeat(1e6) }, 4096)).toBeGreaterThan(4096);
			expect(jsonbSize({ ['k'.repeat(1e6)]: 1 }, 4096)).toBeGreaterThan(4096);
			const encoded = encode.mock.calls.map(([s]) => s?.length ?? 0);
			expect(encoded).toEqual([1, 1]);
		} finally {
			encode.mockRestore();
		}
	});

	it('sizes only plain JSON data', () => {
		expect(jsonbSize({ n: raw('10000000000000001') })).toBeUndefined();
		expect(jsonbSize({ s: 'a\u0000' })).toBeUndefined();
		expect(jsonbSize({ n: 0 })).toBe(26);
	});

	it('refuses lone surrogates and sizes past 2 GiB without wrapping', () => {
		expect(jsonbSize({ s: '\uD800' })).toBeUndefined();
		expect(jsonbSize({ ['\uDC00']: 1 })).toBeUndefined();
		expect(jsonbSize({ s: '😀' })).toBeDefined();
		const big = 'x'.repeat(1048576);
		const size = jsonbSize({ a: [...Array(2048).fill(big), 0] });
		expect(size).toBeGreaterThan(2 ** 31);
	});

	it('sizes jsonb as Postgres does', () => {
		// pg_column_size on Postgres 17.12.
		expect(jsonbSize({ a: 'bc' })).toBe(19);
		expect(jsonbSize({ a: [0, 0] })).toBe(46);
		expect(jsonbSize({ n: Array(200).fill(0) })).toBe(2422);
		expect(jsonbSize({ n: Array(400).fill(0) })).toBe(4822);
		expect(
			jsonbSize({ a: 1.5e-7, b: 12345678901234567, c: 5e-324, d: 1e21 }),
		).toBe(88);
		expect(jsonbSize({ bb: 1, a: 'x', 'é': true })).toBe(48);
	});
});

describe('recall stays in its bounds', () => {
	it('holds limit, max_chars and min_similarity to their ranges', () => {
		const recall = (o: object) => ({ scope, query: 'q', ...o });
		expect(
			ok(
				RecallRequestSchema,
				recall({ limit: 20, max_chars: 0, min_similarity: -1 }),
			),
		).toBe(true);
		expect(ok(RecallRequestSchema, recall({ limit: 0 }))).toBe(false);
		expect(ok(RecallRequestSchema, recall({ limit: 21 }))).toBe(false);
		expect(ok(RecallRequestSchema, recall({ max_chars: 1.5 }))).toBe(false);
		expect(ok(RecallRequestSchema, recall({ max_chars: -1 }))).toBe(false);
		expect(ok(RecallRequestSchema, recall({ min_similarity: 1.1 }))).toBe(
			false,
		);
		expect(ok(RecallRequestSchema, { scope, query: '' })).toBe(false);
	});
});

describe('ids are uuids', () => {
	it('supersedes one note by another', () => {
		expect(ok(SupersedeRequestSchema, { old_id: a, new_id: b })).toBe(true);
		expect(
			ok(SupersedeRequestSchema, { old_id: a, new_id: a.toUpperCase() }),
		).toBe(false);
		expect(ok(SupersedeRequestSchema, { old_id: a, new_id: 'b' })).toBe(false);
	});

	it('forgets by a uuid', () => {
		expect(ok(ForgetRequestSchema, { scope, id: 'not-a-uuid' })).toBe(false);
	});
});
