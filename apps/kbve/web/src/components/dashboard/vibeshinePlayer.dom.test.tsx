// @vitest-environment jsdom
import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: () => null, getSupa: () => null }));
vi.mock('./dashboard-ui', () => ({ DashGateView: () => null }));

const { default: Player } = await import('./ReactVibeshinePlayer');
const { $controlling, $hostStatus, $muted, $playerState, $sessions } =
	await import('./vibeshineService');

const lock = vi.fn(async () => {});
const unlock = vi.fn();
let full: Element | null = null;

beforeEach(async () => {
	vi.stubGlobal('fetch', async () => new Response('{}'));
	Object.defineProperty(navigator, 'keyboard', {
		configurable: true,
		value: { lock, unlock },
	});
	Object.defineProperty(document, 'fullscreenElement', {
		configurable: true,
		get: () => full,
	});
	document.exitFullscreen = async () => {};
	vi.clearAllMocks();
	render(<Player />);
	// The mount's own status check finds no sign-in.
	await act(async () => {});
	await act(async () => {
		$hostStatus.set({ reachable: true });
		$playerState.set('streaming');
	});
});
afterEach(() => {
	cleanup();
	full = null;
	$controlling.set(true);
	$muted.set(false);
	$sessions.set(null);
	vi.unstubAllGlobals();
});

const goFullscreen = () =>
	act(async () => {
		full = document.querySelector('.vibeshine-player__stage');
		document.dispatchEvent(new Event('fullscreenchange'));
	});

describe('the player', () => {
	it('fullscreen leaves the keyboard alone while only watching', async () => {
		await act(async () => $controlling.set(false));
		await goFullscreen();
		expect(lock).not.toHaveBeenCalled();
		expect(screen.getByText('Press Esc to leave fullscreen')).toBeTruthy();
	});

	it('fullscreen takes the keyboard in control, and gives it back on letting go', async () => {
		await goFullscreen();
		expect(lock).toHaveBeenCalledTimes(1);
		expect(screen.getByText('Hold Esc to leave fullscreen')).toBeTruthy();
		await act(async () => $controlling.set(false));
		expect(unlock).toHaveBeenCalledTimes(1);
	});

	it('says over the picture that the sound is off', async () => {
		expect(screen.queryByText(/Sound is off/)).toBeNull();
		await act(async () => $muted.set(true));
		expect(screen.getByText(/Sound is off/)).toBeTruthy();
	});

	it('keeps the sound button on the picture, so fullscreen shows it', async () => {
		await act(async () => $muted.set(true));
		await goFullscreen();
		const stage = document.querySelector('.vibeshine-player__stage');
		expect(stage?.contains(screen.getByText(/Sound is off/))).toBe(true);
	});

	it('will not join a stream it cannot show', async () => {
		await act(async () => {
			$playerState.set('idle');
			$sessions.set([
				{
					width: 1280,
					height: 720,
					fps: 30,
					bitrate_kbps: 5000,
					codec: 'AV1',
				},
			]);
		});
		expect(screen.getByText(/uses AV1, which this browser/)).toBeTruthy();
	});
});
