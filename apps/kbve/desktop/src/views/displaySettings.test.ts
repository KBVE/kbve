import { describe, expect, it } from 'vitest';
import { screenLabel } from './displaySettings';

describe('screenLabel', () => {
	it('says which screen is the Mac and which are external', () => {
		const mac = {
			id: '1552:41055:4251086178',
			name: 'Built-in Retina Display',
			builtin: true,
			width: 4112,
			height: 2658,
			scale: 2,
			connected: true,
		};
		expect(screenLabel(mac, mac.id)).toBe(
			'Mac: Built-in Retina Display, 4112×2658 @2x (this window)',
		);
		expect(
			screenLabel(
				{
					...mac,
					id: '7789:30543:547155',
					name: 'LG HDR 4K',
					builtin: false,
					width: 3840,
					height: 2160,
					scale: 1,
					connected: false,
				},
				mac.id,
			),
		).toBe('External: LG HDR 4K, 3840×2160 @1x (not connected)');
	});
});
