import { beforeEach, describe, expect, it, vi } from 'vitest';

const peek = vi.fn();
const settle = vi.fn();
const gatewayInit = vi.fn(async () => {});
const realGateway = { getSession: vi.fn(async () => ({ session: null })) };
let gatewayLoads = 0;

vi.mock('./auth-peek', () => ({ peekStoredSession: () => peek() }));
vi.mock('./auth-anon', () => ({ settleAnonymous: () => settle() }));
vi.mock('./supa-gateway', () => {
	gatewayLoads++;
	return { initSupa: gatewayInit, getSupa: () => realGateway };
});

describe('supa facade', () => {
	beforeEach(() => {
		vi.resetModules();
		peek.mockReset();
		settle.mockReset();
		gatewayInit.mockClear();
	});

	it('settles anonymous without loading the gateway when nothing is stored', async () => {
		peek.mockResolvedValue('absent');
		const before = gatewayLoads;
		const { initSupa } = await import('./supa');
		await initSupa();
		expect(settle).toHaveBeenCalledTimes(1);
		expect(gatewayInit).not.toHaveBeenCalled();
		expect(gatewayLoads).toBe(before);
	});

	it.each(['present', 'unknown'] as const)(
		'boots the real gateway when the peek says %s',
		async (verdict) => {
			peek.mockResolvedValue(verdict);
			const { initSupa } = await import('./supa');
			await initSupa();
			expect(gatewayInit).toHaveBeenCalledTimes(1);
			expect(settle).not.toHaveBeenCalled();
		},
	);

	it('a gateway method forces the real boot before delegating', async () => {
		const { getSupa } = await import('./supa');
		await getSupa().getSession();
		expect(gatewayInit).toHaveBeenCalledTimes(1);
		expect(realGateway.getSession).toHaveBeenCalledTimes(1);
	});

	it('cancels a deferred subscription before the gateway loads', async () => {
		const { getSupa } = await import('./supa');
		const on = vi.fn(() => () => {});
		(realGateway as any).on = on;
		const off = getSupa().on('auth', () => {});
		off();
		await new Promise((r) => setTimeout(r, 0));
		expect(on).not.toHaveBeenCalled();
	});
});
