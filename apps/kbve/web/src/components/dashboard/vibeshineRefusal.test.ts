import { describe, expect, it } from 'vitest';
import { ApiError, explain, wantsFreshTry } from './vibeshineRefusal';

const said = (status: number, message = 'x') =>
	explain(new ApiError(status, message));

describe('a refusal', () => {
	it('tells a stream that is someone else’s from a missing permission', () => {
		expect(said(403, 'This stream was opened by someone else')).toContain(
			'another account',
		);
		expect(said(403, 'Access restricted')).toContain('not allowed');
	});

	it('tells a busy server from one never set up', () => {
		expect(said(503, 'Too many streams are opening')).toContain('busy');
		expect(said(503, 'Vibeshine proxy not configured')).toContain(
			'not set up',
		);
	});

	it('says what to do about too many streams open', () => {
		expect(said(429, 'Too many streams open')).toContain(
			'Close one on another tab or device',
		);
	});

	it('says what to do about a host busy with other settings', () => {
		const text = said(
			400,
			'Another WebRTC capture is active with different video or audio settings. Disconnect it before switching codec.',
		);
		expect(text).toContain('Stop running app');
		expect(said(400, 'RTSP session already active')).toContain('Moonlight');
	});

	it('passes on what it has no better words for', () => {
		const codec =
			'HEVC is not available on the selected capture adapter.';
		expect(said(400, codec)).toBe(codec);
		expect(explain(new Error('no answer'))).toBe('no answer');
	});

	it('earns a fresh try only when one could help', () => {
		expect(wantsFreshTry(new ApiError(410, ''))).toBe(true);
		expect(wantsFreshTry(new ApiError(504, ''))).toBe(true);
		for (const status of [400, 403, 502, 503])
			expect(wantsFreshTry(new ApiError(status, ''))).toBe(false);
		expect(wantsFreshTry(new Error('504'))).toBe(false);
	});
});
