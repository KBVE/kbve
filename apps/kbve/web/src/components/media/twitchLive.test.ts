// @vitest-environment jsdom
import { afterEach, describe, expect, it } from 'vitest';
import { followsTwitch, setFollowsTwitch, watchTwitch } from './twitchLive';

class FakePlayer {
	static ONLINE = 'online';
	static OFFLINE = 'offline';
	static last: FakePlayer | null = null;
	on: Record<string, () => void> = {};
	muted: boolean;
	options: { channel: string; muted: boolean; parent: string[] };
	paused = false;
	constructor(_host: HTMLElement, options: FakePlayer['options']) {
		this.options = options;
		this.muted = options.muted;
		FakePlayer.last = this;
	}
	addEventListener(e: string, fn: () => void) {
		this.on[e] = fn;
	}
	setMuted(m: boolean) {
		this.muted = m;
	}
	play() {
		this.paused = false;
	}
	pause() {
		this.paused = true;
	}
}

const flush = () => new Promise((r) => setTimeout(r, 0));

afterEach(() => {
	localStorage.clear();
	FakePlayer.last = null;
});

describe('followsTwitch', () => {
	it('is on unless turned off', () => {
		expect(followsTwitch()).toBe(true);
		setFollowsTwitch(false);
		expect(followsTwitch()).toBe(false);
		setFollowsTwitch(true);
		expect(followsTwitch()).toBe(true);
	});
});

describe('watchTwitch', () => {
	it('reports the channel going live and off air', async () => {
		(window as unknown as { Twitch: unknown }).Twitch = { Player: FakePlayer };
		const seen: boolean[] = [];
		const host = document.createElement('div');
		const w = watchTwitch(host, (l) => seen.push(l));
		w.setMuted(false);
		await flush();
		const p = FakePlayer.last!;
		expect(p.options.channel).toBe('kbve');
		expect(p.options.parent).toEqual([location.hostname]);
		expect(p.options.muted).toBe(false);
		p.on.online();
		p.on.offline();
		expect(seen).toEqual([true, false]);
		w.stop();
		expect(p.paused).toBe(true);
		p.on.online();
		expect(seen).toEqual([true, false]);
	});
});
