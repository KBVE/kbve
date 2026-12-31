import { readFileSync, readdirSync } from 'node:fs';
import { expect, it } from 'vitest';
import { BOOK, written } from '../book';
import { potency } from '../potency';
import { spelldb } from '../rows';
import { SPELLS } from '../sorcery';
import { STAVES } from '../staves';

/** Those that are a blow of the sword, which no staff makes stronger. */
const BLOWS = ['cleave', 'whirlwind'];

it('every spell of the book is as strong as what is held makes it', () => {
	const files = readdirSync(import.meta.dirname);
	for (const s of SPELLS.filter(written)) {
		expect(BOOK[s], s).toBeTruthy();
		expect(files, s).toContain(`${s}.ts`);
		if (!BLOWS.includes(s)) expect(readFileSync(`${import.meta.dirname}/${s}.ts`, 'utf8'), s).toMatch(/\{[^}]*\bpower\b[^}]*\}\) (=>|\{)|by\.power/);
	}
});

it('no staff makes a spell weaker, and one of its school makes it stronger than another', () => {
	for (const s of SPELLS) {
		expect(potency(null, s)).toBe(1);
		const all = STAVES.map((ref) => potency(ref, s));
		for (const n of all) expect(n).toBeGreaterThanOrEqual(1);
		if (['fire', 'ice', 'holy', 'arcane'].includes(spelldb[s].school)) expect(Math.max(...all), s).toBeGreaterThan(Math.min(...all));
	}
});
