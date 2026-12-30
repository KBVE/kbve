// @vitest-environment jsdom
import { atom } from 'nanostores';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const h = vi.hoisted(() => ({
	onLive: null as ((live: boolean) => void) | null,
	watching: 0,
	muted: [] as boolean[],
	started: [] as string[],
}));

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(async () => {}) }));
vi.mock('@kbve/droid', async () => {
	const { atom } = await import('nanostores');
	return {
		$auth: atom({ tone: 'staff' }),
		$isStaff: atom(true),
		DroidEvents: { on: vi.fn(), off: vi.fn() },
	};
});
vi.mock('./reelService', async () => {
	const { atom } = await import('nanostores');
	return {
		$reelError: atom(null),
		$reelList: atom([]),
		$reelListError: atom(null),
		$reelNotice: atom(null),
		$reelState: atom('idle'),
		$reelStatus: atom(null),
		formatBytes: (n: number) => `${n} B`,
		refreshReelList: vi.fn(async () => {}),
	};
});
vi.mock('./reelPlayer', () => ({
	ReelPlayer: class {
		async start(_v: HTMLVideoElement, id: string) {
			h.started.push(id);
		}
		stop() {}
	},
}));
vi.mock('./reelDiagnostics', () => ({ bindDiagnostics: () => () => {} }));
vi.mock('./twitchLive', async (orig) => ({
	...(await orig<typeof import('./twitchLive')>()),
	watchTwitch: (_host: HTMLElement, onLive: (l: boolean) => void) => {
		h.onLive = onLive;
		h.watching += 1;
		return {
			setMuted: (m: boolean) => h.muted.push(m),
			stop: () => {
				h.watching -= 1;
				h.onLive = null;
			},
		};
	},
}));

import { $reelList, $reelState } from './reelService';
import { bindReelLive } from './reelLiveBind';

const flush = () => new Promise((r) => setTimeout(r, 0));

function page(): HTMLElement {
	document.body.innerHTML = `
	<div data-reel-live>
		<div data-live-cell><div data-live-stage>
			<video></video>
			<div data-live-twitch></div>
			<button data-act="unmute" hidden></button>
			<button data-act="theater" hidden></button>
			<div data-live-overlay>
				<p data-live-o-title></p><p data-live-o-meta></p>
				<p hidden data-live-o-retry></p><p hidden data-live-o-error></p>
				<button hidden data-live-o-skip data-act="skip"></button>
			</div>
		</div></div>
		<p data-live-now></p><p data-live-size></p>
		<p hidden data-live-twitch-note></p>
		<button data-live-skip data-act="skip"></button>
		<input type="checkbox" checked data-live-follow />
		<span data-live-count></span><p hidden data-live-list-error></p>
		<p data-live-empty></p><ul data-live-queue></ul>
		<p hidden data-live-notice></p>
	</div>`;
	return document.querySelector('[data-reel-live]')!;
}

const reel = (id: string) =>
	({ id, name: id, state: 'Seeding', size: 1, added_at: 1 }) as never;

let play: ReturnType<typeof vi.spyOn>;
let pause: ReturnType<typeof vi.spyOn>;

beforeEach(() => {
	h.onLive = null;
	h.watching = 0;
	h.muted = [];
	h.started = [];
	localStorage.clear();
	play = vi
		.spyOn(HTMLMediaElement.prototype, 'play')
		.mockImplementation(async () => {});
	pause = vi
		.spyOn(HTMLMediaElement.prototype, 'pause')
		.mockImplementation(() => {});
	$reelList.set([reel('a'), reel('b')]);
	$reelState.set('hls');
});

afterEach(() => vi.restoreAllMocks());

describe('bindReelLive and Twitch', () => {
	it('hands the stage to Twitch while KBVE is live, then back', async () => {
		const root = page();
		const unbind = bindReelLive(root);
		await flush();
		expect(h.watching).toBe(1);
		expect(h.started).toEqual(['a']);
		const twitch = root.querySelector<HTMLElement>('[data-live-twitch]')!;
		const note = root.querySelector<HTMLElement>('[data-live-twitch-note]')!;
		expect(twitch.hasAttribute('data-on')).toBe(false);

		h.onLive!(true);
		await flush();
		expect(pause).toHaveBeenCalled();
		expect(twitch.hasAttribute('data-on')).toBe(true);
		expect(note.hidden).toBe(false);
		expect(root.querySelector('[data-live-now]')!.textContent).toBe(
			'KBVE, live on Twitch',
		);

		root.querySelector<HTMLElement>('[data-act=unmute]')!.click();
		expect(h.muted.at(-1)).toBe(false);

		play.mockClear();
		h.onLive!(false);
		await flush();
		expect(play).toHaveBeenCalled();
		expect(twitch.hasAttribute('data-on')).toBe(false);
		expect(note.hidden).toBe(true);
		expect(h.started).toEqual(['a']);
		unbind();
		expect(h.watching).toBe(0);
	});

	it('turning the switch off stops watching and is remembered', async () => {
		const root = page();
		const unbind = bindReelLive(root);
		await flush();
		h.onLive!(true);
		const box = root.querySelector<HTMLInputElement>('[data-live-follow]')!;
		box.checked = false;
		box.dispatchEvent(new Event('change'));
		await flush();
		expect(h.watching).toBe(0);
		expect(
			root.querySelector('[data-live-twitch]')!.hasAttribute('data-on'),
		).toBe(false);
		unbind();

		const again = page();
		const unbind2 = bindReelLive(again);
		await flush();
		expect(
			again.querySelector<HTMLInputElement>('[data-live-follow]')!.checked,
		).toBe(false);
		expect(h.watching).toBe(0);
		unbind2();
	});

	it('picking a reel while live goes back to the reel', async () => {
		const root = page();
		const unbind = bindReelLive(root);
		await flush();
		h.onLive!(true);
		await flush();
		const pick = document.createElement('button');
		pick.dataset.tune = 'b';
		root.append(pick);
		pick.click();
		await flush();
		expect(h.watching).toBe(0);
		expect(h.started.at(-1)).toBe('b');
		expect(
			root.querySelector<HTMLInputElement>('[data-live-follow]')!.checked,
		).toBe(false);
		unbind();
	});
});
