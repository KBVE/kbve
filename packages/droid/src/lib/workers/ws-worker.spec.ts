import { describe, it, expect, vi, afterEach } from 'vitest';
import { wrap } from 'comlink';
import { reconnectDelayMs, type WSInstance } from './ws-worker';

afterEach(() => {
	vi.restoreAllMocks();
});

describe('connect', () => {
	it('offers the token as a subprotocol, again on a redial, and logs neither', async () => {
		vi.useFakeTimers({ toFake: ['setTimeout'] });
		const sockets: { args: unknown[]; onclose?: (e: object) => void }[] = [];
		class FakeSocket {
			static CONNECTING = 0;
			static OPEN = 1;
			readyState = 0;
			args: unknown[];
			constructor(...args: unknown[]) {
				this.args = args;
				sockets.push(this);
			}
			close() {}
		}
		vi.stubGlobal('WebSocket', FakeSocket);
		const log = vi.spyOn(console, 'log').mockImplementation(() => undefined);
		const { port1, port2 } = new MessageChannel();
		self.onconnect?.({ ports: [port2] } as unknown as MessageEvent);
		const ws = wrap<WSInstance>(port1);

		const dialled = ['wss://chat.test/ws', ['kbve.chat', 'a.b.c']];
		await ws.connect('wss://chat.test/ws', ['kbve.chat', 'a.b.c']);
		await ws.connect('wss://chat.test/ws', ['kbve.chat', 'a.b.c']);
		expect(sockets.map((s) => s.args)).toEqual([dialled]);

		sockets[0].onclose?.({ code: 1006, reason: '', wasClean: false });
		await vi.runAllTimersAsync();
		expect(sockets.map((s) => s.args)).toEqual([dialled, dialled]);
		expect(JSON.stringify(log.mock.calls)).not.toContain('a.b.c');

		await ws.close();
		port1.close();
		vi.useRealTimers();
		vi.unstubAllGlobals();
	});
});

describe('reconnectDelayMs', () => {
	it('returns base delay on first attempt', () => {
		vi.spyOn(Math, 'random').mockReturnValue(0);
		expect(reconnectDelayMs(1)).toBe(1000);
	});

	it('doubles each attempt', () => {
		vi.spyOn(Math, 'random').mockReturnValue(0);
		expect(reconnectDelayMs(1)).toBe(1000);
		expect(reconnectDelayMs(2)).toBe(2000);
		expect(reconnectDelayMs(3)).toBe(4000);
		expect(reconnectDelayMs(4)).toBe(8000);
		expect(reconnectDelayMs(5)).toBe(16000);
	});

	it('caps at the 30s ceiling', () => {
		vi.spyOn(Math, 'random').mockReturnValue(0);
		expect(reconnectDelayMs(10)).toBe(30000);
		expect(reconnectDelayMs(100)).toBe(30000);
	});

	it('adds jitter up to 500ms', () => {
		vi.spyOn(Math, 'random').mockReturnValue(0.99999);
		const delay = reconnectDelayMs(1);
		expect(delay).toBeGreaterThanOrEqual(1000);
		expect(delay).toBeLessThan(1500);
	});

	it('treats 0 and negative attempts as the first attempt', () => {
		vi.spyOn(Math, 'random').mockReturnValue(0);
		expect(reconnectDelayMs(0)).toBe(1000);
		expect(reconnectDelayMs(-5)).toBe(1000);
	});
});
