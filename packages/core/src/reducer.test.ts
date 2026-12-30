import { describe, expect, it } from 'vitest';
import { AgentStore, tsCore } from './reducer';
import type { CoreEffect, CoreEvent, CoreState } from './state';
import type { AgentSession, ToolCallRequest } from './types';

const session: AgentSession = {
	id: 's1',
	status: 'idle',
	repo: 'r',
	branch: 'b',
	startedAt: 1,
};

const call = (callId: string, requiresApproval: boolean): ToolCallRequest => ({
	callId,
	tool: 'bash',
	input: {},
	requiresApproval,
});

function run(events: CoreEvent[], from: CoreState = tsCore.initial()) {
	let state = from;
	let effects: CoreEffect[] = [];
	for (const e of events) {
		const r = tsCore.update(state, e);
		state = r.state;
		effects = r.effects;
	}
	return { state, effects };
}

const opened: CoreEvent = {
	type: 'inbound',
	event: { type: 'session.opened', session },
};

describe('agent reducer', () => {
	it('connect emits ws.connect and clears error', () => {
		const config = { url: 'wss://x', token: 't' };
		const { state, effects } = run([
			{ type: 'connect_error', message: 'boom' },
			{ type: 'connect', config },
		]);
		expect(state.connection).toBe('connecting');
		expect(state.error).toBeNull();
		expect(effects).toEqual([{ type: 'ws.connect', config }]);
	});

	it('connect_error goes offline with the message', () => {
		const { state } = run([{ type: 'connect_error', message: 'nope' }]);
		expect(state.connection).toBe('offline');
		expect(state.error).toBe('nope');
	});

	it('increments seq on every update', () => {
		expect(run([{ type: 'connected' }, { type: 'disconnected' }]).state.seq).toBe(2);
	});

	it('does not mutate the previous state', () => {
		const before = tsCore.initial();
		tsCore.update(before, { type: 'connected' });
		expect(before.connection).toBe('offline');
	});

	it('initial() returns independent copies', () => {
		expect(tsCore.initial()).not.toBe(tsCore.initial());
	});

	it('prompt/approve/deny/interrupt are no-ops without a session', () => {
		for (const e of [
			{ type: 'send_prompt', text: 'hi' },
			{ type: 'approve', callId: 'c' },
			{ type: 'deny', callId: 'c' },
			{ type: 'interrupt' },
		] as CoreEvent[]) {
			const { state, effects } = run([e]);
			expect(effects).toEqual([]);
			expect(state.status).toBe('idle');
		}
	});

	it('send_prompt targets the open session', () => {
		const { state, effects } = run([opened, { type: 'send_prompt', text: 'go' }]);
		expect(state.status).toBe('running');
		expect(effects).toEqual([
			{
				type: 'ws.send',
				command: { type: 'prompt', sessionId: 's1', text: 'go' },
			},
		]);
	});

	it('open_session sends session.open', () => {
		const { state, effects } = run([
			{ type: 'open_session', repo: 'r', branch: 'b' },
		]);
		expect(state.status).toBe('connecting');
		expect(effects).toEqual([
			{
				type: 'ws.send',
				command: { type: 'session.open', repo: 'r', branch: 'b' },
			},
		]);
	});

	it('session.opened adopts session status and clears error', () => {
		const { state } = run([
			{ type: 'connect_error', message: 'x' },
			{
				type: 'inbound',
				event: {
					type: 'session.opened',
					session: { ...session, status: 'running' },
				},
			},
		]);
		expect(state.session?.id).toBe('s1');
		expect(state.status).toBe('running');
		expect(state.error).toBeNull();
	});

	describe('transcript', () => {
		const delta = (text: string): CoreEvent => ({
			type: 'inbound',
			event: { type: 'assistant.delta', sessionId: 's1', text },
		});

		it('merges consecutive deltas into one assistant entry', () => {
			const { state } = run([opened, delta('he'), delta('llo')]);
			expect(state.transcript).toHaveLength(1);
			expect(state.transcript[0]).toMatchObject({
				role: 'assistant',
				text: 'hello',
			});
			expect(state.status).toBe('running');
		});

		it('assistant.message never merges into the previous entry', () => {
			const { state } = run([
				delta('a'),
				{
					type: 'inbound',
					event: { type: 'assistant.message', sessionId: 's1', text: 'b' },
				},
			]);
			expect(state.transcript.map((t) => t.text)).toEqual(['a', 'b']);
		});

		it('a delta after a tool result starts a new entry', () => {
			const { state } = run([
				delta('a'),
				{
					type: 'inbound',
					event: {
						type: 'tool.result',
						sessionId: 's1',
						result: { callId: 'c', tool: 'bash', ok: true },
					},
				},
				delta('b'),
			]);
			expect(state.transcript.map((t) => t.role)).toEqual([
				'assistant',
				'tool',
				'assistant',
			]);
		});

		it('formats tool results, with unknown fallback', () => {
			const res = (ok: boolean, error?: string): CoreEvent => ({
				type: 'inbound',
				event: {
					type: 'tool.result',
					sessionId: 's1',
					result: { callId: 'c', tool: 'bash', ok, error },
				},
			});
			expect(run([res(true)]).state.transcript[0].text).toBe('bash ok');
			expect(run([res(false, 'bad')]).state.transcript[0].text).toBe(
				'bash failed: bad',
			);
			expect(run([res(false)]).state.transcript[0].text).toBe(
				'bash failed: unknown',
			);
		});
	});

	describe('approvals', () => {
		const request = (c: ToolCallRequest): CoreEvent => ({
			type: 'inbound',
			event: { type: 'tool.request', sessionId: 's1', call: c },
		});

		it('only approval-requiring calls are queued', () => {
			const { state } = run([
				opened,
				request(call('a', false)),
				request(call('b', true)),
			]);
			expect(state.pendingApprovals.map((c) => c.callId)).toEqual(['b']);
			expect(state.status).toBe('waiting_approval');
		});

		it('an auto-approved call leaves status untouched', () => {
			const { state } = run([opened, request(call('a', false))]);
			expect(state.status).toBe('idle');
			expect(state.pendingApprovals).toEqual([]);
		});

		it('approve removes the call; stays waiting while others remain', () => {
			const base = run([
				opened,
				request(call('a', true)),
				request(call('b', true)),
			]).state;
			const first = run([{ type: 'approve', callId: 'a' }], base);
			expect(first.state.status).toBe('waiting_approval');
			expect(first.effects).toEqual([
				{
					type: 'ws.send',
					command: { type: 'tool.approve', sessionId: 's1', callId: 'a' },
				},
			]);
			const second = run([{ type: 'deny', callId: 'b', reason: 'no' }], first.state);
			expect(second.state.status).toBe('running');
			expect(second.state.pendingApprovals).toEqual([]);
			expect(second.effects).toEqual([
				{
					type: 'ws.send',
					command: {
						type: 'tool.deny',
						sessionId: 's1',
						callId: 'b',
						reason: 'no',
					},
				},
			]);
		});
	});

	it('records diffs and errors', () => {
		const diff = { path: 'a.ts', patch: '@@', additions: 1, deletions: 0 };
		const { state } = run([
			{ type: 'inbound', event: { type: 'diff', sessionId: 's1', diff } },
			{
				type: 'inbound',
				event: { type: 'error', sessionId: 's1', message: 'bad' },
			},
		]);
		expect(state.diffs).toEqual([diff]);
		expect(state.error).toBe('bad');
		expect(state.status).toBe('error');
	});

	describe('closing', () => {
		it('without a session just closes the socket', () => {
			const { state, effects } = run([{ type: 'close_session' }]);
			expect(state.status).toBe('closed');
			expect(effects).toEqual([{ type: 'ws.close' }]);
		});

		it('with a session sends session.close then ws.close', () => {
			const { effects } = run([opened, { type: 'close_session' }]);
			expect(effects).toEqual([
				{
					type: 'ws.send',
					command: { type: 'session.close', sessionId: 's1' },
				},
				{ type: 'ws.close' },
			]);
		});

		it('server session.closed drops the session', () => {
			const { state } = run([
				opened,
				{
					type: 'inbound',
					event: { type: 'session.closed', sessionId: 's1' },
				},
			]);
			expect(state.session).toBeNull();
			expect(state.status).toBe('closed');
		});
	});

	describe('view', () => {
		it('canSend needs connection, a session and no pending approval', () => {
			const online = run([{ type: 'connected' }, opened]).state;
			expect(tsCore.view(online).canSend).toBe(true);
			expect(tsCore.view(run([opened]).state).canSend).toBe(false);
			expect(tsCore.view(run([{ type: 'connected' }]).state).canSend).toBe(false);
			const waiting = run(
				[
					{
						type: 'inbound',
						event: {
							type: 'tool.request',
							sessionId: 's1',
							call: call('a', true),
						},
					},
				],
				online,
			).state;
			const vm = tsCore.view(waiting);
			expect(vm.canSend).toBe(false);
			expect(vm.pendingApproval).toEqual({
				callId: 'a',
				tool: 'bash',
				summary: 'bash',
			});
		});

		it('exposes repo and branch from the session', () => {
			expect(tsCore.view(run([opened]).state)).toMatchObject({
				repo: 'r',
				branch: 'b',
			});
			expect(tsCore.view(tsCore.initial())).toMatchObject({
				repo: null,
				branch: null,
				pendingApproval: null,
			});
		});
	});

	it('AgentStore dispatches, notifies and runs effects', () => {
		const executed: CoreEffect[] = [];
		const store = new AgentStore(tsCore, {
			execute: (eff) => executed.push(eff),
		});
		let notified = 0;
		const unsub = store.subscribe(() => notified++);
		store.dispatch({ type: 'connect', config: { url: 'u', token: 't' } });
		expect(notified).toBe(1);
		expect(store.getSnapshot().connection).toBe('connecting');
		expect(executed).toHaveLength(1);
		unsub();
		store.dispatch({ type: 'connected' });
		expect(notified).toBe(1);
	});
});
