import { beforeEach, describe, expect, it, vi } from 'vitest';

const h = vi.hoisted(() => ({
	/** Each request's status, `waiting` when Rust held no usable token, or `lost` for no answer. */
	answers: [] as (number | 'waiting' | 'lost')[],
	kind: 'held',
	refreshes: 0,
	refreshOk: true,
	waiting: false,
}));

vi.mock('@/bindings', () => {
	const answer = async () => {
		const next = h.answers.shift() ?? 200;
		if (next === 'lost') return { status: 'error', error: 'timed out' };
		return {
			status: 'ok',
			data:
				next === 'waiting'
					? { kind: 'waiting' }
					: { kind: 'answered', status: next, body: '{}' },
		};
	};
	return {
		commands: {
			kbveRequest: vi.fn(answer),
			metricsRead: vi.fn(answer),
			feedRead: vi.fn(answer),
		},
	};
});
vi.mock('@/stores/auth', () => ({
	access: async () => ({ kind: h.kind }),
	freshAccess: async () => {
		h.refreshes++;
		return h.refreshOk;
	},
	useAuthStore: { getState: () => ({ waiting: h.waiting }) },
}));

import { commands } from '@/bindings';
import { dashGet, feedGet, kbveFetch, metricsGet } from './kbveFetch';
import { WaitingError } from './waiting';

const sent = vi.mocked(commands.kbveRequest);
const read = vi.mocked(commands.metricsRead);

beforeEach(() => {
	sent.mockClear();
	read.mockClear();
	Object.assign(h, {
		answers: [],
		kind: 'held',
		refreshes: 0,
		refreshOk: true,
		waiting: false,
	});
});

describe('dashGet', () => {
	it('refreshes once and retries after a 401', async () => {
		h.answers = [401, 200];
		expect((await dashGet('/dashboard/argo/x')).status).toBe(200);
		expect(h.refreshes).toBe(1);
	});

	it('hands back the 401 when the session cannot refresh', async () => {
		h.answers = [401];
		h.refreshOk = false;
		expect((await dashGet('/dashboard/argo/x')).status).toBe(401);
	});

	it('does not retry a 403', async () => {
		h.answers = [403, 200];
		expect((await dashGet('/dashboard/argo/x')).status).toBe(403);
		expect(h.refreshes).toBe(0);
	});

	it('sends nothing without a usable token', async () => {
		h.kind = 'waiting';
		await expect(dashGet('/dashboard/argo/x')).rejects.toThrow(WaitingError);
		h.kind = 'out';
		await expect(dashGet('/dashboard/argo/x')).rejects.toThrow('Sign in first');
		expect(sent).not.toHaveBeenCalled();
	});

	it('waits, rather than fails, when a refused token cannot be refreshed or the answer is lost', async () => {
		h.waiting = true;
		h.refreshOk = false;
		for (const answer of [401, 'waiting', 'lost'] as const) {
			h.answers = [answer];
			await expect(dashGet('/dashboard/argo/x')).rejects.toThrow(WaitingError);
		}
		expect(sent).toHaveBeenCalledTimes(3);
	});

	it("takes the mail client's paths and full kbve.com URLs alike", async () => {
		await kbveFetch('/mail/threads?limit=20');
		await kbveFetch(new URL('https://kbve.com/mail/me'));
		const paths = sent.mock.calls.map((c) => c[1]);
		expect(paths).toEqual(['/mail/threads?limit=20', '/mail/me']);
	});
});

describe('metricsGet', () => {
	it('refreshes once and retries after a 401', async () => {
		h.answers = [401, 200];
		expect((await metricsGet('/api/v1/perf?limit=1')).status).toBe(200);
		expect(h.refreshes).toBe(1);
		expect(read.mock.calls).toEqual([
			['/api/v1/perf?limit=1'],
			['/api/v1/perf?limit=1'],
		]);
		expect(sent).not.toHaveBeenCalled();
	});

	it('waits, sending nothing, without a usable token', async () => {
		h.kind = 'waiting';
		await expect(metricsGet('/api/v1/perf')).rejects.toThrow(WaitingError);
		expect(read).not.toHaveBeenCalled();
	});
});

describe('feedGet', () => {
	const SECURITY = '/data/dashboard/security.json';

	it('asks without the sign-in, once, and hands back a refusal', async () => {
		h.kind = 'waiting';
		h.answers = [401];
		expect((await feedGet(SECURITY)).status).toBe(401);
		expect(vi.mocked(commands.feedRead).mock.calls).toEqual([[SECURITY]]);
		expect(h.refreshes).toBe(0);
		expect(sent).not.toHaveBeenCalled();
		expect(read).not.toHaveBeenCalled();
	});

	it('waits when the connection is down', async () => {
		h.answers = ['lost', 'lost'];
		await expect(feedGet(SECURITY)).rejects.toThrow('timed out');
		h.waiting = true;
		await expect(feedGet(SECURITY)).rejects.toThrow(WaitingError);
	});
});
