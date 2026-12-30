import { describe, expect, it } from 'vitest';
import { ForgetRequestSchema } from '../src/memory-schema.ts';

const scope = 'repo:kbve/workspace';
const id = '0193c1c4-0000-7000-8000-000000000001';

describe('a forget request names exactly what it forgets', () => {
	it('reads a scope with or without an id', () => {
		expect(ForgetRequestSchema.parse({ scope, id })).toEqual({ scope, id });
		expect(ForgetRequestSchema.parse({ scope })).toEqual({ scope });
	});

	it('refuses a misspelled id rather than forgetting the whole scope', () => {
		expect(
			ForgetRequestSchema.safeParse({ scope, note_id: id }).success,
		).toBe(false);
	});
});
