import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { layout } from './menu';
import { Face, type View } from './ui';

const written: string[] = [];
vi.mock('./letters', () => ({ come: 0, long: (text: string, size: number) => (text.length * size) / 2, write: (text: string) => (written.push(text), { on: [], width: 1, height: 1, foot: 1 }) }));
vi.mock('./art', () => ({ DOTS: 32, TILE: 64, isLong: () => false, sheet: () => null, tile: () => [0, 0] }));

type Menu = NonNullable<View['menu']>;
const boxes: [colour: string, x: number, y: number, w: number, h: number][] = [];
const canvas = () => {
	const g = { fillStyle: '', fillRect: (...at: [number, number, number, number]) => boxes.push([g.fillStyle, ...at]) };
	return { width: 0, height: 0, getContext: () => new Proxy(g, { get: (of, k) => Reflect.get(of, k) ?? (() => {}) }) };
};
const pile = (ref: string, x: number) => ({ ref: ref as Menu['laid'][number]['ref'], rarity: 'common', count: 1, left: 1, x, y: 0, turned: false });
const cells = { width: 10, height: 5 };

function draws(table: Partial<NonNullable<NonNullable<Menu['other']>['table']>>) {
	const menu: Menu = {
		on: null, cells: { width: 10, height: 6 }, laid: [pile('potion', 0)], worn: {}, wants: null, goes: null, land: null, called: 'Ann',
		other: { name: 'Bo', sells: false, cells, laid: [{ ...pile('apple', 0), fresh: true }], slots: [], totals: [], table: { cells, laid: [pile('coin', 0)], agreed: false, they: false, can: true, more: 0, notice: null, ...table } },
		tip: null, empty: null, photo: null, totals: [['Armor', '3']], stores: [],
	};
	written.length = boxes.length = 0;
	new Face(canvas() as unknown as HTMLCanvasElement).window({ menu } as unknown as View, 640, 480);
	return { said: [...written], drawn: [...boxes] };
}

describe('the window of a trade with another player', () => {
	beforeEach(() => {
		vi.stubGlobal('document', { createElement: canvas });
		vi.stubGlobal('ImageData', class { data = new Uint8ClampedArray(64); });
	});
	afterEach(() => vi.unstubAllGlobals());

	it('has both by their names, what each offers and where to agree, and nothing that is worn', () => {
		const { said } = draws({});
		for (const text of ['Ann', 'Bo', 'On offer', 'Agree', 'Y', 'Pack']) expect(said).toContain(text);
		for (const text of ['Agreed', 'take all', 'Armor']) expect(said).not.toContain(text);
	});

	it('shows who has agreed, what is new and what there is no place for', () => {
		const { said, drawn } = draws({ they: true, more: 3, notice: { text: 'Bo has changed the offer', bad: false } });
		for (const text of ['Agreed', '+3', 'Bo has changed the offer']) expect(said).toContain(text);
		const at = layout(640, 480, { width: 10, height: 6 }, cells, [], cells);
		expect(drawn.filter(([colour]) => colour === '#ff8a3c').map(([, x, y]) => [x, y])).toEqual([[at.other.x, at.other.y]]);
	});
});
