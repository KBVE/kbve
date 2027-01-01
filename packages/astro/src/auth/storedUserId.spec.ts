import 'fake-indexeddb/auto';
import { expect, it, vi } from 'vitest';
import { AuthBridge } from './AuthBridge';

const KEY = 'sb-ref-auth-token';
const bridgeFor = () => new AuthBridge('https://ref.supabase.co', 'anon');

it('names whose session is stored, however old, and nobody after it is gone', async () => {
	const bridge = bridgeFor();
	expect(await bridge.storedUserId()).toBeNull();
	await bridge['storage'].setItem(KEY, JSON.stringify({ expires_at: 1, user: { id: 'ann' } }));
	expect(await bridge.storedUserId()).toBe('ann');
	await bridge['storage'].clearAll();
	expect(await bridge.storedUserId()).toBeNull();
});

it('rejects when the store cannot be read, or not opened', async () => {
	const bridge = bridgeFor();
	await bridge.storedUserId();
	vi.spyOn(bridge['storage']['db']!.kv, 'get').mockRejectedValue(new Error('read'));
	await expect(bridge.storedUserId()).rejects.toThrow('read');
	expect(await bridge['storage'].getItem(KEY)).toBeNull();

	vi.spyOn(console, 'warn').mockImplementation(() => {});
	const open = vi.spyOn(indexedDB, 'open').mockImplementation(() => {
		throw new Error('blocked');
	});
	await expect(bridgeFor().storedUserId()).rejects.toThrow('cannot be read');
	open.mockRestore();
});
