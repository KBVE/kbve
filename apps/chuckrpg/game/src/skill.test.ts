import { describe, expect, it } from 'vitest';
import { Skills, action, level, needs } from './skill';

describe('a profession', () => {
	it('rises by its own curve', () => {
		expect(needs('mining', 1)).toBe(50);
		expect(needs('mining', 2)).toBe(Math.round(50 * 2 ** 1.6));
		expect(level('mining', 0)).toBe(0);
		expect(level('mining', 49)).toBe(0);
		expect(level('mining', 50)).toBe(1);
		expect(level('mining', 1e12)).toBe(99);
	});

	it('tells of a level once it is reached', () => {
		const skills = new Skills();
		expect(skills.gain('mining', 30)).toBeNull();
		expect(skills.gain('mining', 30)).toBe(1);
		expect(new Skills(skills.xp).level('mining')).toBe(1);
	});

	it('reads its actions from the rows', () => {
		const coal = action('mining', 'gather-coal');
		expect(coal.required_level).toBe(0);
		expect(coal.outputs?.[0].item_ref).toBe('coal');
		expect(action('mining', 'gather-copper-ore').tool_refs).toContain('pickaxe');
	});
});
