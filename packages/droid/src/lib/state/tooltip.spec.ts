import { describe, it, expect, vi } from 'vitest';
import { $activeTooltip, openTooltip, closeTooltip } from './tooltip';
import { $activeTooltip as fromBarrelModule } from './ui';
import { DroidEvents } from '../workers/events';

describe('lean tooltip state', () => {
	it('shares one atom with the ui module', () => {
		expect(fromBarrelModule).toBe($activeTooltip);
	});

	it('sets and clears the active tooltip', () => {
		openTooltip('a');
		expect($activeTooltip.get()).toBe('a');
		closeTooltip('b');
		expect($activeTooltip.get()).toBe('a');
		closeTooltip('a');
		expect($activeTooltip.get()).toBeNull();
	});

	it('still reaches DroidEvents listeners once the bus has loaded', async () => {
		const handler = vi.fn();
		DroidEvents.on('tooltip-opened', handler);
		openTooltip('x');
		await vi.waitFor(() =>
			expect(handler).toHaveBeenCalledWith({ id: 'x' }),
		);
		DroidEvents.off('tooltip-opened', handler);
		closeTooltip();
	});
});
