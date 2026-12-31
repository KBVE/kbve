import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import english from '../../../../schemas/i18n/locales/en/game.chuckrpg.json';
import { called } from './systems/carry';
import { GATHERS } from './ally';
import { FLOORS } from './floors';
import { SLOTS } from './menu';
import { fits } from './pack';
import { GREENS } from './villages';
import * as rows from './rows';
import { choose, flat, isWord, languages, worded, words } from './words';

const catalog = flat(english);
const sources = (of: string): string[] =>
	readdirSync(of, { withFileTypes: true }).flatMap((f) => (f.isDirectory() ? sources(join(of, f.name)) : /(?<!test|fixture)\.ts$/.test(f.name) ? [join(of, f.name)] : []));

describe('the words of the game', () => {
	it('has everything that is asked for, and asks for everything it has', () => {
		const code = sources(import.meta.dirname).map((f) => readFileSync(f, 'utf8')).join('\n');
		const family = (key: string) => key.replace(/_(one|two|few|many|other)$/, '');
		// These are put together from what they are for.
		const made = /^(some|limbs|sheet|traits|pack\.slots|pack\.schools|book\.schools|pack\.rarity|settings\.speeds|keys)\.|^pack\.(armor|attack|health|mana)$|^government$/;
		const villages = new Set(GREENS.slice(1).map(({ ref }) => `chart.${ref}`));
		for (const key of villages) expect(isWord(key), key).toBe(true);
		for (const key of Object.keys(catalog)) if (!made.test(key) && !villages.has(key)) expect(code, key).toContain(`'${family(key)}'`);
		for (const { name } of FLOORS) expect(isWord(name)).toBe(true);
		for (const slot of Object.keys(SLOTS)) expect(isWord(`pack.slots.${fits(slot)}`)).toBe(true);
		for (const ref of GATHERS) expect(isWord(`some.${ref}`)).toBe(true);
	});

	it('leaves no slot unfilled where the government is named', () => {
		expect(words('names.clerk')).toBe('Government clerk');
		expect(words('talk.clerk.poor', { count: 5, purse: 2 })).not.toMatch(/\{\{/);
	});

	it('counts as a language does', () => {
		expect([1, 2].map((count) => words('title.coins', { count }))).toEqual(['1 coin', '2 coins']);
		const polish = { 'title.coins_one': '{{count}} moneta', 'title.coins_few': '{{count}} monety', 'title.coins_many': '{{count}} monet', 'title.coins_other': '{{count}} monety' };
		expect([1, 3, 5].map((count) => worded(polish, 'pl', 'title.coins', { count }))).toEqual(['1 moneta', '3 monety', '5 monet']);
	});

	it('falls back to English, and names the government in the language it has', () => {
		expect(worded({}, 'es', 'title.coins', { count: 1 })).toBe('1 coin');
		expect(worded({ government: 'Gobierno' }, 'es', 'names.clerk')).toBe('Gobierno clerk');
		expect(worded({}, 'es', 'names.ally')).toBe('Ally');
	});

	it('takes the first language wanted that there is', () => {
		expect(choose([null, 'pt-BR', 'es'], ['en', 'pt', 'es'])).toBe('pt');
		expect(choose(['xx'], ['en', 'pt'])).toBe('en');
		expect(languages.map((l) => l.code)).toContain('en');
	});

	it('names a limb by what it is and not by its side', () => {
		expect(called({ limb: 'upperarm_l' } as never)).toBe('arm');
		expect(called({ limb: 'horn' } as never)).toBe('horn');
	});

	it('has nearly all that the rows say in every language it is in', () => {
		const all = new Set<string>();
		type Row = { name?: string; description?: string; role?: string; flavor_text?: readonly { trigger: string; messages: readonly string[] }[]; actions?: readonly { name: string }[] };
		for (const db of [rows.itemdb, rows.npcdb, rows.professiondb, rows.spelldb])
			for (const { name, description, role, flavor_text = [], actions = [] } of Object.values(db) as Row[])
				for (const t of [name, description, role, ...actions.map((a) => a.name), ...flavor_text.filter((f) => f.trigger !== 'kin').flatMap((f) => f.messages)]) if (t && !t.includes('{')) all.add(t);
		const files = import.meta.glob<Record<string, string>>('./said/*.json', { eager: true, import: 'default' });
		expect(Object.keys(files).map((f) => f.slice(7, -5)).sort()).toEqual(languages.map((l) => l.code).filter((c) => c !== 'en').sort());
		for (const [file, of] of Object.entries(files)) {
			const missing = [...all].filter((t) => !of[t]);
			for (const { name, description } of Object.values(rows.spelldb)) expect([of[name], of[description]], `${file} ${name}`).not.toContain(undefined);
			expect(missing.length, `${file} has no ${missing.join(' | ')}`).toBeLessThan(all.size / 10);
		}
	});
});
