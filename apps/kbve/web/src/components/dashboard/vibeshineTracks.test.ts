import { describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

class FakeStream {
	tracks: unknown[] = [];
	getTracks() {
		return this.tracks;
	}
	addTrack(t: unknown) {
		this.tracks.push(t);
	}
}
vi.stubGlobal('MediaStream', FakeStream);

const { attachTrack, playOrMute, $muted } = await import('./vibeshineService');

function fakeVideo(play: () => Promise<void>) {
	return {
		srcObject: null as unknown,
		muted: false,
		play: vi.fn(play),
	} as unknown as HTMLVideoElement & {
		play: ReturnType<typeof vi.fn>;
	};
}

describe('vibeshine tracks', () => {
	it('keeps video and audio in one stream when they arrive apart', () => {
		const v = fakeVideo(async () => undefined);
		const video = { kind: 'video' } as MediaStreamTrack;
		const audio = { kind: 'audio' } as MediaStreamTrack;
		attachTrack(v, video);
		attachTrack(v, audio);
		attachTrack(v, video);
		expect((v.srcObject as unknown as FakeStream).tracks).toEqual([
			video,
			audio,
		]);
	});

	it('plays muted when unmuted play is refused', async () => {
		let calls = 0;
		const v = fakeVideo(async () => {
			if (calls++ === 0) throw new Error('NotAllowedError');
		});
		vi.spyOn(console, 'warn').mockImplementation(() => undefined);
		await playOrMute(v);
		expect(v.muted).toBe(true);
		expect($muted.get()).toBe(true);
		expect(v.play).toHaveBeenCalledTimes(2);
	});
});
