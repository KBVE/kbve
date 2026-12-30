import { beforeEach, describe, expect, it, vi } from 'vitest';

const m = vi.hoisted(() => ({ peek: vi.fn(), getSession: vi.fn(), rpc: vi.fn() }));
vi.mock('@/lib/auth-peek', () => ({ peekStoredSession: m.peek }));
vi.mock('@/lib/supa', () => ({ getSupa: () => ({ getSession: m.getSession, rpc: m.rpc }) }));

import { staffPermissions } from './staffPermissions';

beforeEach(() => {
	vi.resetAllMocks();
	m.peek.mockResolvedValue('present');
	m.getSession.mockResolvedValue({ session: { access_token: 'tok' } });
	m.rpc.mockResolvedValue(0x201);
});

describe('staffPermissions', () => {
	it('asks once with a live session', async () => {
		expect(await staffPermissions()).toBe(0x201);
		expect(m.rpc.mock.calls).toEqual([['staff_permissions']]);
	});

	it('never loads the gateway for a visitor with nothing stored', async () => {
		m.peek.mockResolvedValue('absent');
		expect(await staffPermissions()).toBe(0);
		expect(m.getSession).not.toHaveBeenCalled();
		expect(m.rpc).not.toHaveBeenCalled();
	});

	it.each([
		['has ended', () => m.getSession.mockResolvedValue({ session: null })],
		['cannot be read', () => m.getSession.mockRejectedValue(new Error('no worker'))],
	])('does not ask when the stored session %s', async (_what, arrange) => {
		arrange();
		expect(await staffPermissions()).toBe(0);
		expect(m.rpc).not.toHaveBeenCalled();
	});

	it('takes a refusal as not staff, without a retry', async () => {
		m.rpc.mockRejectedValue(new Error('permission denied for function staff_permissions'));
		expect(await staffPermissions()).toBe(0);
		expect(m.rpc).toHaveBeenCalledTimes(1);
	});
});
