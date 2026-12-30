import { afterEach, expect, it, vi } from 'vitest';
import { $connectionStatus, $disconnect, connect, reconnect } from './service';
import { $authToken } from './auth';
import { registerChatHost } from './registry';

afterEach(() => {
	vi.useRealTimers();
	$connectionStatus.set('disconnected');
	Reflect.deleteProperty(window, 'kbve');
});

it('hands the socket the token as a subprotocol, never in the address', async () => {
	const dial = vi.fn(async () => undefined);
	const ws = { connect: dial, getStatus: async () => 'connecting' };
	Object.assign(window, { kbve: { ws } });
	await connect('wss://chat.test/ws', 'a.b.c');
	expect(dial).toHaveBeenCalledWith('wss://chat.test/ws', ['kbve.chat', 'a.b.c']);
});

it('stops waiting for a worker that never answers, and offers to reconnect', async () => {
	vi.useFakeTimers();
	const ws = { connect: () => new Promise(() => {}), getStatus: vi.fn() };
	Object.assign(window, { kbve: { ws } });
	const dialled = connect('wss://chat.test/ws', 'a.b.c');
	await vi.advanceTimersByTimeAsync(15_000);
	await dialled;
	expect($connectionStatus.get()).toBe('error');
	expect($disconnect.get()?.kind).toBe('failed');
});

it('reconnects with the token usable now, not the one read at boot', async () => {
	registerChatHost({
		boot: async () => {},
		authBridge: { getSession: async () => ({ access_token: 'new' }) } as never,
	});
	$authToken.set('old');
	const dial = vi.fn(async () => undefined);
	Object.assign(window, {
		kbve: { ws: { connect: dial, getStatus: async () => 'connecting' } },
	});
	await reconnect('wss://chat.test/ws');
	expect(dial).toHaveBeenCalledWith('wss://chat.test/ws', ['kbve.chat', 'new']);
});
