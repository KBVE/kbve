import { beforeEach, expect, it, vi } from 'vitest';

const h = vi.hoisted(() => ({ session: {} as object | null }));
vi.mock('@/bindings', () => ({
	commands: { discordStartConversation: vi.fn() },
}));
vi.mock('@/stores/auth', () => ({ usableSession: async () => h.session }));

import { commands } from '@/bindings';
import { startConversation } from './startConversation';

const start = vi.mocked(commands.discordStartConversation);
const waiting = { status: 'ok', data: 'waiting' } as const;

beforeEach(() => {
	start.mockReset();
	h.session = {};
});

it('says it waits, then starts by itself', async () => {
	start.mockResolvedValueOnce(waiting);
	start.mockResolvedValueOnce({ status: 'ok', data: 'started' });
	const onWait = vi.fn();
	expect(await startConversation(onWait, () => true)).toEqual({ started: true, error: null });
	expect(onWait).toHaveBeenCalledTimes(1);
});

it('names the account it is for, and none when a person pressed', async () => {
	start.mockResolvedValue({ status: 'ok', data: 'started' });
	await startConversation(() => {}, () => true, 'user-1');
	await startConversation(() => {}, () => true);
	expect(start.mock.calls).toEqual([['user-1'], [null]]);
});

it('is dropped when no longer wanted or signed out meanwhile', async () => {
	start.mockResolvedValue(waiting);
	const dropped = { started: false, error: null };
	expect(await startConversation(() => {}, () => false)).toEqual(dropped);
	h.session = null;
	expect(await startConversation(() => {}, () => true)).toEqual(dropped);
	expect(start).toHaveBeenCalledTimes(2);
});

it('hands on a real error', async () => {
	start.mockResolvedValue({ status: 'error', error: 'no microphone' });
	expect(await startConversation(() => {}, () => true)).toEqual({
		started: false,
		error: 'no microphone',
	});
});
