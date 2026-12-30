import { describe, expect, it, vi } from 'vitest';
import {
	cleanupDevOpsStore,
	initializeDevOpsStore,
	useDevOpsStore,
} from './devopsStore';

describe('devops store owners', () => {
	it('starts once for the first owner and stops after the last', () => {
		const initialize = vi.fn(async () => undefined);
		const cleanup = vi.fn();
		useDevOpsStore.setState({ initialize, cleanup });

		initializeDevOpsStore();
		initializeDevOpsStore();
		expect(initialize).toHaveBeenCalledTimes(1);

		cleanupDevOpsStore();
		expect(cleanup).not.toHaveBeenCalled();
		cleanupDevOpsStore();
		expect(cleanup).toHaveBeenCalledTimes(1);

		cleanupDevOpsStore();
		expect(cleanup).toHaveBeenCalledTimes(1);
	});
});
