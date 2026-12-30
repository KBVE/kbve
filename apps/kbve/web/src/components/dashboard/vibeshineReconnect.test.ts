import { describe, expect, it } from 'vitest';
import {
	frameWatch,
	FROZEN_MS,
	DISCONNECT_GRACE_MS,
	MAX_RECONNECTS,
	judgeAppStatus,
	judgeConnectionState,
	nextReconnectDelay,
	reconnectLabel,
} from './vibeshineReconnect';

describe('vibeshine reconnect', () => {
	it('backs off 1s, 2s, 4s, then gives up', () => {
		expect(MAX_RECONNECTS).toBe(3);
		expect(nextReconnectDelay('failed', true, 0)).toBe(1000);
		expect(nextReconnectDelay('disconnected', true, 1)).toBe(2000);
		expect(nextReconnectDelay('error', true, 2)).toBe(4000);
		expect(nextReconnectDelay('error', true, 3)).toBeNull();
	});

	it('never retries a user disconnect', () => {
		expect(nextReconnectDelay('user', true, 0)).toBeNull();
	});

	it('never retries a stream that was never up', () => {
		expect(nextReconnectDelay('error', false, 0)).toBeNull();
		expect(nextReconnectDelay('failed', false, 0)).toBeNull();
	});

	it('an initial failure is the no-direct-path error, a later one a drop', () => {
		expect(judgeConnectionState('failed', false)).toBe('no-direct-path');
		expect(judgeConnectionState('failed', true)).toBe('drop');
	});

	it('a disconnect only counts once the stream has been up, after a grace', () => {
		expect(DISCONNECT_GRACE_MS).toBe(3000);
		expect(judgeConnectionState('disconnected', true)).toBe('grace');
		expect(judgeConnectionState('disconnected', false)).toBe('ignore');
		expect(judgeConnectionState('connected', false)).toBe('connected');
		expect(judgeConnectionState('connecting', true)).toBe('ignore');
		expect(judgeConnectionState('closed', true)).toBe('ignore');
	});

	it('labels the attempt', () => {
		expect(reconnectLabel(2)).toBe('Reconnecting… (2/3)');
	});

	it('ends a stream only after its app was seen running', () => {
		expect(judgeAppStatus(false, true)).toBe('running');
		expect(judgeAppStatus(true, false)).toBe('ended');
		expect(judgeAppStatus(false, false)).toBe('unknown');
		expect(judgeAppStatus(true, undefined)).toBe('unknown');
	});
});

describe('vibeshine frozen picture', () => {
	it('fires once the frame count has stood still for FROZEN_MS', () => {
		const frozen = frameWatch();
		expect(frozen(100, 0, false)).toBe(false);
		expect(frozen(100, FROZEN_MS - 1, false)).toBe(false);
		expect(frozen(100, FROZEN_MS, false)).toBe(true);
	});

	it('restarts the clock on every new frame', () => {
		const frozen = frameWatch();
		frozen(1, 0, false);
		frozen(2, FROZEN_MS - 1, false);
		expect(frozen(2, FROZEN_MS + 1, false)).toBe(false);
		expect(frozen(2, 2 * FROZEN_MS - 1, false)).toBe(true);
	});

	it('does not count time in a hidden tab, nor a stream with no count yet', () => {
		const frozen = frameWatch();
		frozen(5, 0, false);
		expect(frozen(5, FROZEN_MS * 3, true)).toBe(false);
		expect(frozen(5, FROZEN_MS * 3 + 1, false)).toBe(false);
		const none = frameWatch();
		none(null, 0, false);
		expect(none(null, FROZEN_MS * 2, false)).toBe(false);
	});
});
