import { describe, expect, it, vi } from 'vitest';

vi.mock('./online/zone', () => ({ offers: true }));
import { Picker } from './screens';
import { USUAL, change, preferences, settled, turns } from './settings';

describe('settings', () => {
	it('are the usual ones wherever what was kept makes no sense', () => {
		for (const text of [null, '', '{', '7', '{"look":99,"fps":"no"}', '{"look":1.5}', '[]']) expect(settled(text)).toEqual(USUAL);
		expect(settled('{"look":4,"flips":true}')).toEqual({ look: 4, flips: true, fps: true, chime: true, alone: false });
		expect(settled('{"online":false}').alone).toBe(false);
		expect(settled('{"alone":true}').alone).toBe(true);
		expect(settled('{"chime":false}').chime).toBe(false);
	});

	it('go round, either way, and tell on how the view turns', () => {
		const of = { ...USUAL };
		const [across, up] = turns(of);
		expect(up).toBe(across);
		change('look', 1, of);
		expect(turns(of)[0]).toBeGreaterThan(across);
		for (let i = 0; i < 4; i++) change('look', 1, of);
		expect(of.look).toBe(USUAL.look);
		change('look', -1, of);
		expect(turns(of)[0]).toBeLessThan(across);
		change('flips', 1, of);
		expect(Math.sign(turns(of)[1])).toBe(-1);
	});

	it('let a guest play alone, and nobody whose character is on the server', () => {
		const shown = (held: boolean) => preferences(USUAL, held).rows.some((r) => r.does === 'set alone');
		expect([shown(false), shown(true)]).toEqual([true, false]);
	});

	it('are changed by the keys to either side, or by choosing the line', () => {
		const p = new Picker(preferences(USUAL));
		for (const [line, name] of ['language', 'look'].entries()) {
			p.on = line;
			expect([p.key('ArrowRight'), p.key('ArrowLeft'), p.key('Enter')]).toEqual([`set ${name}`, `set ${name} -1`, `set ${name}`]);
		}
		p.on = 6;
		expect([p.key('ArrowRight'), p.key('Enter'), p.key('Escape')]).toEqual([null, 'controls', 'back']);
	});
});
