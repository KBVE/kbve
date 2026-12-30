// @vitest-environment jsdom
import { act, cleanup, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { $auth, AuthPresets } from '@kbve/droid/state/auth';

const m = vi.hoisted(() => ({ rpc: vi.fn(), perms: vi.fn() }));
vi.mock('@/lib/supa', () => ({ getSupa: () => ({ rpc: m.rpc }) }));
vi.mock('./staffPermissions', () => ({ staffPermissions: m.perms }));

import ReactAccountKeys from './ReactAccountKeys';
import ReactAccountWebhooks from './ReactAccountWebhooks';

const start = $auth.get();
const settle = (tone: 'loading' | 'anon' | 'auth') =>
	$auth.set({
		...start,
		tone,
		flags: tone === 'auth' ? AuthPresets.USER : AuthPresets.GUEST,
		id: tone === 'auth' ? 'u1' : '',
	});

beforeEach(() => {
	m.rpc.mockReset().mockResolvedValue([]);
	m.perms.mockReset().mockResolvedValue(0);
});
afterEach(() => {
	cleanup();
	$auth.set(start);
});

describe('developer access on the account page', () => {
	it.each(['loading', 'anon'] as const)('asks the database nothing while %s', async (tone) => {
		settle(tone);
		await act(async () => {
			render(
				<>
					<ReactAccountKeys />
					<ReactAccountWebhooks />
				</>,
			);
		});
		expect(m.rpc).not.toHaveBeenCalled();
		expect(m.perms).not.toHaveBeenCalled();
	});

	it('asks once the session is there', async () => {
		settle('loading');
		await act(async () => {
			render(
				<>
					<ReactAccountKeys />
					<ReactAccountWebhooks />
				</>,
			);
		});
		await act(async () => settle('auth'));
		expect(m.perms).toHaveBeenCalledTimes(1);
		expect(m.rpc.mock.calls.map(([fn]) => fn).sort()).toEqual(['kbve_api_key_list', 'kbve_webhook_list']);
	});
});
