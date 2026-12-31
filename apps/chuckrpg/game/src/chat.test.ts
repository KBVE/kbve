import { afterEach, describe, expect, it, vi } from 'vitest';
import { Chat, LONGEST, command } from './chat';

const typed = (chat: Chat, text: string) => [...text].forEach((key) => chat.key({ code: `Key${key}`, key, ctrlKey: false, metaKey: false }));
const press = (chat: Chat, code: string) => chat.key({ code, key: code, ctrlKey: false, metaKey: false });

describe('chat', () => {
	afterEach(() => vi.unstubAllGlobals());

	it('signs in beside the address, never in it', async () => {
		const dialled: unknown[][] = [];
		vi.stubGlobal('WebSocket', class {
			constructor(...args: unknown[]) {
				dialled.push(args);
			}
		});
		new Chat(async () => 'a.b.c', 'wss://chat.test/gamechat', () => 0).start();
		await vi.waitFor(() => expect(dialled).toEqual([['wss://chat.test/gamechat?game=psx', ['kbve.chat', 'a.b.c']]]));
	});

	it('shows what was said in the room, and what the server tells, and nothing else', () => {
		const chat = new Chat(async () => null, '', () => 0);
		chat.hear(JSON.stringify({ kind: 'chat', sender: 'zoe', platform: 'arpg', channel: '#general', content: 'hi' }));
		chat.hear(JSON.stringify({ kind: 'notice', sender: 'system', channel: '#general', content: 'Slow down' }));
		chat.hear(JSON.stringify({ kind: 'chat', sender: 'x', channel: '#elsewhere', content: 'no' }));
		chat.hear(JSON.stringify({ kind: 'event:kill', sender: 'x', channel: '#general', content: 'no' }));
		chat.hear('not json');
		chat.hear('null');
		expect(chat.shown().lines).toEqual([{ from: 'zoe', text: 'hi', game: 'arpg' }, { from: null, text: 'Slow down' }]);
	});

	it('chimes for what is said as it is said, but not for what the server tells of before', () => {
		let [now, chimes] = [0, 0];
		const chat = new Chat(async () => null, '', () => now);
		chat.heard = () => chimes++;
		(chat as unknown as { hush: number }).hush = 1500;
		chat.hear(JSON.stringify({ kind: 'chat', sender: 'zoe', platform: 'psx', content: 'earlier' }));
		now = 2000;
		chat.hear(JSON.stringify({ kind: 'notice', sender: 'system', content: 'Slow down' }));
		chat.hear(JSON.stringify({ kind: 'chat', sender: 'zoe', platform: 'chuckrpg', content: 'hi' }));
		expect(chimes).toBe(1);
		expect(chat.shown().lines[0]).toEqual({ from: 'zoe', text: 'earlier' });
		expect(chat.state).toBe('off');
	});

	it('lets lines go after a while, but has them all while one writes', () => {
		let now = 0;
		const chat = new Chat(async () => null, '', () => now);
		chat.hear(JSON.stringify({ kind: 'chat', sender: 'zoe', content: 'hi' }));
		now = 20000;
		expect(chat.shown().lines).toEqual([]);
		chat.typing = '';
		expect(chat.shown().lines).toHaveLength(1);
	});

	it('keeps commands to itself, but lets a word for a bot through', () => {
		expect(['/ping', '  /me waves', '\uff0fping'].map(command)).toEqual([true, true, true]);
		expect(['!ping', 'ping', 'hi /ping', 'hi!'].map(command)).toEqual([false, false, false, false]);
		const chat = new Chat(async () => null, '', () => 0);
		chat.say('/ping');
		expect(chat.shown().lines).toEqual([{ from: null, text: 'Commands are not sent to chat.' }]);
	});

	it('is written to by keys, and tells one who is not signed in why it went nowhere', () => {
		const chat = new Chat(async () => null, '', () => 0);
		chat.typing = '';
		typed(chat, 'Hix');
		press(chat, 'Backspace');
		chat.key({ code: 'KeyA', key: 'a', ctrlKey: true, metaKey: false });
		expect(chat.typing).toBe('Hi');
		press(chat, 'Enter');
		expect(chat.typing).toBeNull();
		expect(chat.shown().lines).toEqual([{ from: null, text: 'Sign in at the title to chat.' }]);
		chat.typing = 'x'.repeat(LONGEST);
		typed(chat, 'y');
		expect(chat.typing).toHaveLength(LONGEST);
		press(chat, 'Escape');
		expect(chat.typing).toBeNull();
	});
});
