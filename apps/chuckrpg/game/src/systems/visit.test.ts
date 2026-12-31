import { describe, expect, it } from 'vitest';
import { layout, over } from '../menu';
import type { Game } from '../game';
import { Pack } from '../pack';
import { quick } from '../quick';
import { TABS, beside, keyed, strip } from '../tabs';
import { at, visit } from './visit';

const game = () => ({ book: null, map: null, menu: null, photo: null, pack: new Pack(), quick: quick(), spell: 'fireball', choosing: 0, feet: { x: 1, z: 2 }, outside: true, north: 0, stage: { canvas: { width: 640, height: 360 } } }) as unknown as Game;

describe('the pages', () => {
	it('open one in place of another with the pointer left where it was, and shut by their own', () => {
		const g = game();
		for (const from of TABS)
			for (const to of TABS) {
				if (from === to) continue;
				visit(g, from.tab);
				const was = g.menu ?? g.book;
				if (was) [was.x, was.y] = [33, 44];
				visit(g, to.tab);
				expect([at(g), [g.map, g.menu, g.book].filter(Boolean).length]).toEqual([to.tab, 1]);
				const now = g.menu ?? g.book;
				if (was && now) expect([now.x, now.y]).toEqual([33, 44]);
				visit(g, to.tab);
				expect(at(g)).toBeNull();
			}
	});

	it('puts back in the pack what was in the hand', () => {
		const g = game();
		g.pack.add('potion');
		visit(g, 'pack');
		const { x, y } = g.pack.grid.placed[0];
		g.pack.click(x + 0.5, y + 0.5);
		expect(g.pack.hand).not.toBeNull();
		visit(g, 'sheet');
		expect([g.pack.hand, g.pack.count('potion')]).toEqual([null, 1]);
	});

	it('go round by the keys either way', () => {
		expect(TABS.map(({ tab }) => beside(tab, 'KeyD'))).toEqual([...TABS.slice(1), TABS[0]].map((t) => t.tab));
		for (const { tab, key } of TABS) expect([beside(beside(tab, 'ArrowLeft')!, 'ArrowRight'), keyed(`Key${key}`), beside(tab, 'KeyW')]).toEqual([tab, tab, null]);
	});

	it.each([[480, 360], [640, 360], [854, 480]])('have their tabs clear of each other and of the rest of the pack at %i by %i', (width, height) => {
		const g = game();
		Object.assign(g.stage.canvas, { width, height });
		visit(g, 'pack');
		const { height: rows } = g.pack.grid;
		const p = layout(width, height, { width: g.pack.grid.width, height: Math.max(rows, 8) });
		const all = TABS.map(({ tab }) => p.tabs![tab]);
		all.forEach((t, i) => i && expect(t.x).toBeGreaterThanOrEqual(all[i - 1].x + all[i - 1].w));
		expect(all.at(-1)!.x + all.at(-1)!.w).toBeLessThanOrEqual(p.shut.x);
		expect(p.y - 7).toBeGreaterThanOrEqual(0);
		expect(p.y + p.h + 7).toBeLessThanOrEqual(height);
		expect(p.grid.y - 13 - 12).toBeGreaterThanOrEqual(all[0].y + all[0].h);
		const own = strip(layout(width, height, g.pack.grid)).spells;
		Object.assign(g.menu!, { x: own.x + 2, y: own.y + 2 });
		expect(over(g)).toBe('tab spells');
	});
});
