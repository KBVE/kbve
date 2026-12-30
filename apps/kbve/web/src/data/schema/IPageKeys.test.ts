import { describe, expect, it } from 'vitest';

import { INpcSchema } from './INpcSchema';
import { IObjectSchema } from './IObjectSchema';

const refused = (schema: { safeParse: (v: unknown) => { error?: { issues: { code: string; keys?: string[] }[] } } }, row: object) =>
	(schema.safeParse(row).error?.issues ?? []).filter((i) => i.code === 'unrecognized_keys').flatMap((i) => i.keys ?? []);

describe('a table row beside its proto message', () => {
	it.each([
		['itemdb', IObjectSchema],
		['npcdb', INpcSchema],
	] as const)('%s refuses a key the contract has no field for', (_, schema) => {
		expect(refused(schema, { not_in_the_proto: 1 })).toEqual(['not_in_the_proto']);
	});

	it.each([
		['itemdb', IObjectSchema],
		['npcdb', INpcSchema],
	] as const)('%s takes the keys of the page it renders as', (_, schema) => {
		expect(refused(schema, { template: 'doc', sidebar: { hidden: true }, i18n: {} })).toEqual([]);
	});
});
