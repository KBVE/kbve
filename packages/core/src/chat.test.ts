import { describe, expect, it } from 'vitest';
import { MAX_CHAT_LENGTH, chatCore } from './chat';
import type { ChatEvent, ChatMessage, ChatState } from './chat';

const config = { game: 'g', channel: '#c', platform: 'web', nick: 'ann' };

function run(events: ChatEvent[], from: ChatState = chatCore.initial()) {
	let state = from;
	let effects: ReturnType<typeof chatCore.update>['effects'] = [];
	for (const e of events) {
		const r = chatCore.update(state, e);
		state = r.state;
		effects = r.effects;
	}
	return { state, effects };
}

const online: ChatEvent[] = [
	{ type: 'connect', config },
	{ type: 'connected' },
];

const inbound = (content: string): ChatEvent => ({
	type: 'inbound',
	message: {
		kind: 'chat',
		sender: 'bob',
		platform: 'web',
		channel: '#c',
		content,
	} satisfies ChatMessage,
});

describe('chat reducer', () => {
	it('connect adopts config, resets entries and emits chat.connect', () => {
		const { state, effects } = run([inbound('old'), { type: 'connect', config }]);
		expect(state).toMatchObject({
			connection: 'connecting',
			channel: '#c',
			platform: 'web',
			nick: 'ann',
			entries: [],
		});
		expect(effects).toEqual([{ type: 'chat.connect', config }]);
	});

	it('send echoes locally under the nick and emits an anonymous-sender message', () => {
		const { state, effects } = run([...online, { type: 'send', content: 'hi' }]);
		expect(state.entries).toHaveLength(1);
		expect(state.entries[0].message.sender).toBe('ann');
		expect(effects).toEqual([
			{
				type: 'chat.send',
				message: {
					kind: 'chat',
					sender: '',
					platform: 'web',
					channel: '#c',
					content: 'hi',
				},
			},
		]);
	});

	it('echo falls back to "me" with no nick', () => {
		const { state } = run([
			{ type: 'connect', config: { ...config, nick: '' } },
			{ type: 'connected' },
			{ type: 'send', content: 'hi' },
		]);
		expect(state.entries[0].message.sender).toBe('me');
	});

	it.each([
		['offline', [] as ChatEvent[], 'hi'],
		['empty', online, ''],
		['too long', online, 'x'.repeat(MAX_CHAT_LENGTH + 1)],
	])('send is dropped when %s', (_n, setup, content) => {
		const { state, effects } = run([...setup, { type: 'send', content }]);
		expect(effects).toEqual([]);
		expect(state.entries).toEqual([]);
	});

	it('send accepts exactly MAX_CHAT_LENGTH', () => {
		const { effects } = run([
			...online,
			{ type: 'send', content: 'x'.repeat(MAX_CHAT_LENGTH) },
		]);
		expect(effects).toHaveLength(1);
	});

	it('caps entries at 200, keeping the newest', () => {
		const events = Array.from({ length: 250 }, (_, i) => inbound(`m${i}`));
		const { state } = run(events);
		expect(state.entries).toHaveLength(200);
		expect(state.entries[0].message.content).toBe('m50');
		expect(state.entries[199].message.content).toBe('m249');
	});

	it('entry ids are unique', () => {
		const { state } = run([inbound('a'), inbound('b'), inbound('c')]);
		expect(new Set(state.entries.map((e) => e.id)).size).toBe(3);
	});

	it('close goes offline and emits chat.close', () => {
		const { state, effects } = run([...online, { type: 'close' }]);
		expect(state.connection).toBe('offline');
		expect(effects).toEqual([{ type: 'chat.close' }]);
	});

	it('connect_error records the message', () => {
		const { state } = run([{ type: 'connect_error', message: 'x' }]);
		expect(state).toMatchObject({ connection: 'offline', error: 'x' });
	});

	it('view reflects connection', () => {
		expect(chatCore.view(run(online).state)).toMatchObject({
			online: true,
			canSend: true,
			channel: '#c',
		});
		expect(chatCore.view(chatCore.initial()).canSend).toBe(false);
	});

	it('initial() does not share the entries array', () => {
		const a = chatCore.initial();
		a.entries.push({ id: 'x', message: {} as ChatMessage });
		expect(chatCore.initial().entries).toEqual([]);
	});
});
