import { describe, expect, it } from 'vitest';
import { choose, leafs, onto, pages, press, presses, schools, standing, teaches, turnTo } from './bookpage';
import { quick } from './quick';
import { spelldb } from './rows';
import type { Rect } from './screens';
import { SPELLS } from './sorcery';
import { isWord } from './words';

const craft = {
	name: 'Smithing',
	max_level: 20,
	experience_curve: { base_xp: 50, growth_factor: 1.6 },
	actions: [{ ref: 'late', name: 'Late', required_level: 9 }, { ref: 'nail', name: 'Nail', required_level: 0 }, { ref: 'pick', name: 'Pick', required_level: 3 }],
	unlocks: [{ level: 5, description: 'A knack.' }, { level: 9, action_ref: 'late' }],
};
const over = (a: Rect, b: Rect) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
const game = () => ({ book: null as Parameters<typeof turnTo>[0]['book'], choosing: 0, quick: quick(), spell: SPELLS[0] as (typeof SPELLS)[number], stage: { canvas: { width: 640, height: 360 } } });
const at = (g: ReturnType<typeof game>, r: Rect) => Object.assign(g.book!, { x: r.x + r.w / 2, y: r.y + r.h / 2 });

describe('the book', () => {
	it('has every spell once, by its school, and a word for each school', () => {
		expect(schools().flatMap((s) => s.spells).sort()).toEqual([...SPELLS].sort());
		for (const { school, spells } of schools()) {
			expect(isWord(`book.schools.${school}`), school).toBe(true);
			for (const s of spells) expect(spelldb[s].school).toBe(school);
		}
	});

	it('fits in the smallest picture there is, with nothing over anything else', () => {
		for (const [w, h] of [[640, 360], [480, 360], [960, 540]])
			for (const crafts of [1, 8, 9, 15]) {
				for (const { school, spells } of schools()) {
				const p = pages(w, h, crafts, school);
				expect(p.spells.map((r) => r.of)).toEqual(spells);
				expect([p.x - 3, p.y - 3, w - p.x - p.w - 3, h - p.y - p.h - 3].every((n) => n >= 0)).toBe(true);
				const [a, b] = [[...p.heads, ...p.spells, ...p.places], p.rows];
				for (const all of [a, b]) all.forEach((r, i) => {
					expect(Object.values(p.tabs).some((t) => over(r, t)) || Object.values(p.tabs).some((t) => over(t, p.shut))).toBe(false);
					expect(r.x >= p.x && r.x + r.w <= p.x + p.w && r.y + r.h <= p.y + p.h).toBe(true);
					for (const o of all.slice(0, i)) expect(over(r, o)).toBe(false);
				});
				expect(Math.max(...[...p.heads, ...p.spells].map((r) => r.y + r.h))).toBeLessThanOrEqual(p.reads.spells - 10);
				expect(p.reads.spells - 10 - p.spells[0].y).toBeGreaterThanOrEqual(p.spells[0].h * 9);
				expect(p.reads.spells + 13).toBeLessThan(p.places[0].y);
				expect(p.rows.at(-1)!.y + p.rows.at(-1)!.h).toBeLessThanOrEqual(p.reads.skills - 10);
				}
			}
	});

	it('tells what can be pressed from what can only be read', () => {
		const g = game();
		turnTo(g, 'spells');
		const p = pages(640, 360, 9, g.book!.school);
		const on = (r: Rect) => presses(at(g, r) && g);
		expect([p.shut, p.tabs.skills, p.heads[0], p.spells[0], p.places[0]].map(on)).toEqual([true, true, true, true, true]);
		g.quick[0] = null;
		expect(on(p.places[0])).toBe(false);
		g.book!.leaf = 'skills';
		expect(on(p.rows[0])).toBe(false);
	});

	it('opens at the leaf asked for, turns to the other, and shuts by the key of its own', () => {
		const g = game();
		turnTo(g, 'skills');
		expect(g.book).toEqual({ leaf: 'skills', school: spelldb[SPELLS[0]].school, x: 320, y: 180 });
		turnTo(g, 'spells');
		expect(g.book?.leaf).toBe('spells');
		turnTo(g, 'spells');
		expect(g.book).toBeNull();
	});

	it('puts the spell under the pointer at the number pressed, and chooses the one clicked', () => {
		const g = game();
		turnTo(g, 'spells');
		at(g, pages(640, 360, 1, 'fire').heads.find((r) => r.school === spelldb.rally.school)!);
		press(g);
		expect([g.book?.school, g.spell]).toEqual([spelldb.rally.school, SPELLS[0]]);
		const p = pages(640, 360, 1, spelldb.rally.school);
		at(g, p.spells.find((r) => r.of === 'rally')!);
		leafs(g, 'Digit4');
		expect([g.quick[3], g.spell]).toEqual(['rally', SPELLS[0]]);
		press(g);
		expect(g.spell).toBe('rally');
		at(g, p.places[1]);
		press(g);
		expect([g.spell, g.book?.school]).toEqual([g.quick[1], spelldb[g.quick[1]!].school]);
		at(g, p.tabs.skills);
		press(g);
		expect(g.book?.leaf).toBe('skills');
		expect(onto({ leaf: 'skills', school: 'fire', x: p.rows[0].x + 1, y: p.rows[0].y + 1 }, 640, 360, 1)).toEqual({ craft: 0 });
	});

	it('turns through all its schools by the keys, and round again', () => {
		const g = game();
		turnTo(g, 'spells');
		const first = g.book!.school;
		const seen = schools().map(() => (leafs(g, 'KeyS'), g.book!.school));
		expect([new Set(seen).size, seen.at(-1)]).toEqual([schools().length, first]);
		leafs(g, 'ArrowUp');
		expect(g.book!.school).toBe(seen.at(-2));
	});

	it.each(['spells', 'skills', 'sheet'] as const)('is shut by a click on its corner, at its %s', (leaf) => {
		const g = game();
		turnTo(g, leaf);
		at(g, pages(640, 360, 1, 'fire').shut);
		press(g);
		expect(g.book).toBeNull();
	});

	it('shows the numbers when one is chosen, and leaves the spell be where a number has none', () => {
		const g = game();
		g.quick = quick(['heal']);
		choose(g, 0);
		choose(g, 5);
		expect([g.spell, g.choosing > 0]).toEqual(['heal', true]);
	});
});

describe('a profession in the book', () => {
	it('tells how far it is to the next level, and is whole at the last', () => {
		expect(standing(craft, 0)).toMatchObject({ level: 0, share: 0, had: 0, wants: 50 });
		expect(standing(craft, 25).share).toBeCloseTo(0.5, 6);
		expect(standing(craft, 50)).toMatchObject({ level: 1, share: 0 });
		expect(standing(craft, 1e9)).toMatchObject({ level: 20, share: 1, wants: 0, next: null });
	});

	it('teaches next what comes at the lowest level still ahead, of its actions and of what its row says', () => {
		expect([0, 3, 5, 9].map((l) => teaches(craft, l))).toEqual([{ level: 3, what: 'Pick' }, { level: 5, what: 'A knack.' }, { level: 9, what: 'Late' }, null]);
		expect(teaches({ name: 'Bare', max_level: 9, experience_curve: craft.experience_curve }, 0)).toBeNull();
	});
});
