import { describe, expect, it } from 'vitest';
import { feedLabel } from './VoiceFeed';

describe('feedLabel', () => {
	it('names who said each line', () => {
		expect(feedLabel({ role: 'user', content: 'Amy, hi' })).toBe('You');
		expect(
			feedLabel({ role: 'assistant', content: 'One sec.', kind: 'holding' }),
		).toBe('Amy, while thinking');
		expect(
			feedLabel({ role: 'assistant', content: 'Thirty-one.', kind: 'reply' }),
		).toBe('Amy');
		expect(
			feedLabel({ role: 'assistant', content: 'Merged.', kind: 'master' }),
		).toBe('Master');
		expect(feedLabel({ role: 'assistant', content: 'Hi' })).toBe('Onichan');
	});

	it('says why a turn was hers and when she was cut off', () => {
		expect(feedLabel({ role: 'user', content: 'Amy, hi', why: 'name' })).toBe(
			'You, to Amy',
		);
		expect(
			feedLabel({
				role: 'user',
				content: 'and then?',
				why: 'conversation',
			}),
		).toBe('You, in conversation');
		expect(feedLabel({ role: 'user', content: 'hm', why: 'none' })).toBe(
			'You, not for Amy',
		);
		expect(
			feedLabel({
				role: 'assistant',
				content: 'Two',
				kind: 'reply',
				cut: true,
			}),
		).toBe('Amy, cut off');
	});
});
