import { describe, expect, it } from 'vitest';
import { canRun, lastRun } from './schedulesView';

describe('schedulesView', () => {
	it('lets DASHBOARD_MANAGE staff and superadmins run, not viewers', () => {
		expect(canRun(0)).toBe(false);
		expect(canRun(0x100)).toBe(false);
		expect(canRun(0x100 | 0x200)).toBe(true);
		expect(canRun(0x40000000)).toBe(true);
	});

	it('holds the button while the last pipeline is unfinished', () => {
		expect(lastRun(undefined)).toEqual({ text: 'Not run yet', busy: false });
		expect(lastRun({ id: 7, status: 'success', web_url: '' })).toEqual({ text: 'Pipeline #7 success', busy: false });
		expect(lastRun({ id: 8, status: 'running', web_url: '' })).toEqual({ text: 'Pipeline #8 is running', busy: true });
		expect(lastRun({ id: 9, status: 'waiting_for_resource', web_url: '' }).busy).toBe(true);
	});
});
