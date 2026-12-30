import { beforeEach, describe, expect, it } from 'vitest';
import {
	$activeMessages,
	$away,
	$caps,
	$channels,
	$feedReset,
	$nick,
	$typing,
	handleIncoming,
	resetCore,
	seedHistory,
	type ChatMessage,
} from './store';

const line = (nick: string, text: string) =>
	`:${nick}!u@h PRIVMSG #general :${text}\r\n`;

function msg(id: string, timestamp: number): ChatMessage {
	return {
		id,
		nick: 'a',
		content: id,
		channel: '#general',
		timestamp,
		type: 'message',
	};
}

describe('chat store', () => {
	beforeEach(() => resetCore());

	it('gives every tab the same ids for the same frame', () => {
		const frame = { id: '1700000000000-7', ts: 1_700_000_000_000 };
		handleIncoming(line('ann', 'hi') + line('bo', 'yo'), {}, frame);
		const first = $activeMessages.get().map((m) => [m.id, m.timestamp]);

		resetCore();
		handleIncoming(line('ann', 'hi') + line('bo', 'yo'), {}, frame);
		const second = $activeMessages.get().map((m) => [m.id, m.timestamp]);

		expect(first).toEqual([
			['1700000000000-7:1', frame.ts],
			['1700000000000-7:2', frame.ts],
		]);
		expect(second).toEqual(first);
	});

	it('merges history under live lines without doubling an overlap', () => {
		handleIncoming(line('ann', 'live'), {}, { id: 'f-1', ts: 300 });
		const reset = $feedReset.get();

		seedHistory('#general', [
			msg('old', 100),
			msg('f-1:1', 300),
			msg('mid', 200),
		]);

		expect($activeMessages.get().map((m) => m.id)).toEqual([
			'old',
			'mid',
			'f-1:1',
		]);
		expect($activeMessages.get()[2].content).toBe('live');
		expect($feedReset.get()).toBe(reset + 1);
	});

	it('takes ids, times and replies from ergo tags', () => {
		handleIncoming(
			'@time=2026-10-28T03:55:18.126Z;msgid=7e8n;+draft/reply=i968 :bo!~bo@h PRIVMSG #general :reply from bo\r\n',
		);
		expect($activeMessages.get()[0]).toMatchObject({
			id: '7e8n',
			msgid: '7e8n',
			replyTo: 'i968',
			nick: 'bo',
			timestamp: Date.parse('2026-10-28T03:55:18.126Z'),
		});
	});

	it('records caps from ACK and LIST', () => {
		const seen: string[][] = [];
		const onCaps = (c: ReadonlySet<string>) => seen.push([...c]);
		handleIncoming(':irc CAP ann ACK :message-tags echo-message\r\n', {
			onCaps,
		});
		handleIncoming(':irc CAP ann LIST :batch draft/chathistory\r\n', {
			onCaps,
		});
		expect(seen).toEqual([
			['message-tags', 'echo-message'],
			['batch', 'draft/chathistory'],
		]);
		expect($caps.get().has('echo-message')).toBe(false);
	});

	it('seeds a chathistory batch instead of appending it live', () => {
		const live: string[] = [];
		handleIncoming(
			line('ann', 'live now'),
			{},
			{ id: 'f-9', ts: Date.parse('2026-10-28T04:00:00Z') },
		);
		const batch = [
			'@draft/chathistory-end;time=2026-10-28T03:55:19.634Z :irc BATCH +1 chathistory #general',
			'@msgid=_75x;time=2026-10-28T03:55:17.223Z;batch=1 :HistServ!HistServ@localhost PRIVMSG #general :ann joined the channel',
			'@msgid=i968;time=2026-10-28T03:55:17.724Z;batch=1 :ann!~ann@h PRIVMSG #general :hello from ann',
			'@time=2026-10-28T03:55:19.634Z :irc BATCH -1',
		].join('\r\n');
		handleIncoming(`${batch}\r\n`, {
			onHistory: (_c, msgs) => live.push(...msgs.map((m) => m.id)),
		});
		expect($activeMessages.get().map((m) => [m.type, m.content])).toEqual([
			['message', 'hello from ann'],
			['message', 'live now'],
		]);
		expect(live).toEqual(['i968']);
	});

	it('matches a server copy to a line kept under a frame id', () => {
		seedHistory('#general', [{ ...msg('f-1:1', 1000), content: 'same' }]);
		seedHistory('#general', [
			{ ...msg('srv', 1800), content: 'same', msgid: 'srv' },
		]);
		expect($activeMessages.get().map((m) => m.id)).toEqual(['f-1:1']);
	});

	it('tracks typing until the typist sends', () => {
		$nick.set('ann');
		handleIncoming('@+typing=active :bo!~bo@h TAGMSG #general\r\n');
		handleIncoming('@+typing=active :ann!~ann@h TAGMSG #general\r\n');
		expect(Object.keys($typing.get()['#general'] ?? {})).toEqual(['bo']);
		handleIncoming(line('bo', 'done typing'));
		expect(Object.keys($typing.get()['#general'] ?? {})).toEqual([]);
	});

	it('keeps the member list true through NAMES, NICK and QUIT', () => {
		$channels.set(
			new Map([
				[
					'#general',
					{ name: '#general', topic: '', users: ['stale'], unread: 0 },
				],
			]),
		);
		handleIncoming(
			':irc 353 cy = #general :bo cy @ann\r\n:irc 366 cy #general :End of NAMES list\r\n',
		);
		expect($channels.get().get('#general')).toMatchObject({
			users: ['bo', 'cy', 'ann'],
			ops: ['ann'],
		});
		handleIncoming(
			':ann!~a@h NICK annie\r\n:bo!~b@h QUIT :Quit: https://spam\r\n',
		);
		expect($channels.get().get('#general')).toMatchObject({
			users: ['cy', 'annie'],
			ops: ['annie'],
		});
		const notices = $activeMessages.get().map((m) => m.content);
		expect(notices).toEqual(['ann is now annie', 'bo left']);
	});

	it('marks a member away without them leaving', () => {
		$channels.set(
			new Map([
				['#general', { name: '#general', topic: '', users: [], unread: 0 }],
			]),
		);
		const asked: string[] = [];
		handleIncoming(
			':irc 353 cy = #general :fud cy\r\n:irc 366 cy #general :End of NAMES list\r\n',
			{ onNames: (channel) => asked.push(channel) },
		);
		expect(asked).toEqual(['#general']);

		handleIncoming(
			':irc 352 cy #general ~fud h irc fud G :0 fud\r\n:irc 352 cy #general ~cy h irc cy H :0 cy\r\n',
		);
		expect([...$away.get()]).toEqual(['fud']);

		handleIncoming(':fud!~f@h AWAY\r\n');
		expect($away.get().size).toBe(0);
		handleIncoming(':fud!~f@h AWAY :User is currently disconnected\r\n');
		expect([...$away.get()]).toEqual(['fud']);

		expect($channels.get().get('#general')?.users).toEqual(['fud', 'cy']);
		expect($activeMessages.get()).toEqual([]);
	});
});
