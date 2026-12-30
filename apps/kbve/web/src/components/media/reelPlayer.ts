import { atom } from 'nanostores';
import type HlsType from 'hls.js';
import { authedApiFetch, ApiError } from '@/lib/apiFetch';
import {
	DroidEvents,
	addToast,
	type ReelStreamStage,
	type ReelStreamErrorCode,
	type ReelStreamPayload,
} from '@kbve/droid';
import {
	$reelError,
	$reelName,
	$reelNotice,
	$reelState,
	$reelStatus,
	REEL_PATH,
	backoffMs,
	mediaToken,
	mediaUrl,
	setMediaCookie,
	type ReelDetail,
} from './reelService';
import {
	addShift,
	lowerLevel,
	pickLevel,
	pickSubtitle,
	pickTrack,
	remember,
	remembered,
	saveShift,
	savedShift,
	subtitleChoice,
	type Choice,
} from './reelChoices';

export interface ReelEpisode {
	key: string;
	name: string;
	size: number;
	default: boolean;
}

export const $reelEpisodes = atom<ReelEpisode[]>([]);
export const $reelEpisode = atom<string | null>(null);
/** Best first. */
export const $reelQualities = atom<Choice[]>([]);
/** The chosen level, or null to follow the connection. */
export const $reelQuality = atom<number | null>(null);
/** What is on screen while following the connection. */
export const $reelShowing = atom<number | null>(null);
export const $reelAudios = atom<Choice[]>([]);
export const $reelAudio = atom<number>(0);
export const $reelSubtitles = atom<Choice[]>([]);
export const $reelSubtitle = atom<number | null>(null);
/** Seconds the subtitles are moved by, or null where they cannot be. */
export const $reelShift = atom<number | null>(null);

const MIME = 'application/vnd.apple.mpegurl';
// A torrent may take minutes to give up the pieces its index is in.
const MAX_POLLS = 120;
const MAX_RECONNECTS = 4;
// Playing this much since the last drop makes the next one the first again.
const STEADY_SECS = 20;
// A skip or a start costs an encode: buffering that soon says nothing about the
// connection.
const SETTLE_MS = 15000;
const STALLS_BEFORE_LOWER = 2;

type Media = 'hls' | 'native';

function playPath(key: string, suffix: string): string {
	return `/play/${encodeURIComponent(key)}${suffix}`;
}

export class ReelPlayer {
	private hls: HlsType | null = null;
	private media: Media | null = null;
	private generation = 0;
	private video: HTMLVideoElement | null = null;
	private id: string | null = null;
	private key: string | null = null;
	private token = '';
	private timers = new Set<ReturnType<typeof setTimeout>>();
	private off: (() => void)[] = [];
	private resumeAt = 0;
	private settledAt = 0;
	private stalls = 0;
	private reconnects = 0;
	private droppedAt = 0;
	/** Where each cue was before it was moved. */
	private cues = new WeakMap<TextTrackCue, [number, number]>();

	async start(video: HTMLVideoElement, id: string, key?: string) {
		const gen = this.begin();
		this.video = video;
		this.id = id;
		this.key = null;
		this.resumeAt = 0;
		this.reconnects = 0;
		$reelError.set(null);
		$reelNotice.set(null);
		$reelName.set(null);
		$reelEpisodes.set([]);
		$reelEpisode.set(null);
		$reelState.set('loading');
		this.emit('loading', 'Loading…');
		if (!(await this.authorise(gen))) return;
		if (!(await this.describe(id, gen))) return;
		$reelState.set('probing');
		this.emit('probing', 'Preparing stream…');
		const files = await this.poll<ReelEpisode[]>('/play', gen);
		if (!files) return;
		if (!files.length) {
			this.fail('nothing in this reel can be played', 'unsupported');
			return;
		}
		$reelEpisodes.set(files);
		const chosen =
			files.find((f) => f.key === key) ??
			files.find((f) => f.default) ??
			files[0];
		await this.open(chosen.key, gen);
	}

	/** Plays another file of the same reel. */
	async setEpisode(key: string) {
		if (!this.video || !this.id || key === this.key) return;
		const gen = this.begin();
		this.resumeAt = 0;
		this.reconnects = 0;
		$reelError.set(null);
		$reelState.set('probing');
		this.emit('probing', 'Preparing stream…');
		if (!(await this.authorise(gen))) return;
		await this.open(key, gen);
	}

	/** Tries again where it stopped. */
	async retry() {
		if (!this.video || !this.id) return;
		if (!this.key) {
			await this.start(this.video, this.id);
			return;
		}
		const gen = this.begin();
		this.reconnects = 0;
		$reelError.set(null);
		$reelState.set('probing');
		this.emit('probing', 'Preparing stream…');
		if (!(await this.authorise(gen))) return;
		if (!(await this.describe(this.id, gen))) return;
		await this.open(this.key, gen);
	}

	setQuality(level: number | null) {
		$reelQuality.set(level);
		const all = $reelQualities.get();
		remember(
			'quality',
			level === null
				? null
				: (all.find((q) => q.index === level)?.label ?? null),
		);
		if (!this.hls) return;
		const next = level ?? pickLevel(all, null);
		if (next !== null) this.show(next);
		this.settle();
	}

	setAudio(index: number) {
		$reelAudio.set(index);
		const track = $reelAudios.get().find((a) => a.index === index);
		remember('audio', track ? track.lang || 'und' : null);
		if (this.hls) this.hls.audioTrack = index;
		this.settle();
	}

	setSubtitle(index: number | null) {
		const track = $reelSubtitles.get().find((s) => s.index === index);
		remember('subtitle', subtitleChoice(track));
		this.showSubtitle(index);
	}

	private showSubtitle(index: number | null) {
		$reelSubtitle.set(index);
		if (!this.hls) return;
		this.hls.subtitleDisplay = true;
		this.hls.subtitleTrack = index ?? -1;
		$reelShift.set(
			index === null ? null : savedShift(this.key ?? '', this.trackName()),
		);
		this.moveCues();
	}

	/** Moves the subtitles by this many seconds more. Zero puts them back. */
	shiftSubtitles(by: number) {
		const now = $reelShift.get();
		if (now === null) return;
		const next = by === 0 ? 0 : addShift(now, by);
		$reelShift.set(next);
		saveShift(this.key ?? '', this.trackName(), next);
		this.moveCues();
	}

	private trackName(): string {
		const at = $reelSubtitle.get();
		return $reelSubtitles.get().find((s) => s.index === at)?.label ?? '';
	}

	private moveCues() {
		const by = $reelShift.get() ?? 0;
		const name = this.trackName();
		for (const track of Array.from(this.video?.textTracks ?? [])) {
			if (track.label !== name || !track.cues) continue;
			for (const cue of Array.from(track.cues)) {
				let at = this.cues.get(cue);
				if (!at) {
					if (by === 0) continue;
					at = [cue.startTime, cue.endTime];
					this.cues.set(cue, at);
				}
				cue.startTime = Math.max(0, at[0] + by);
				cue.endTime = Math.max(0, at[1] + by);
			}
		}
	}

	stop(reset = true) {
		this.begin();
		if (this.video) {
			try {
				this.video.pause();
				this.video.removeAttribute('src');
				this.video.load();
			} catch {
				void 0;
			}
		}
		if (!reset) return;
		this.video = null;
		this.id = null;
		$reelState.set('idle');
		$reelError.set(null);
		$reelNotice.set(null);
		$reelStatus.set(null);
		$reelEpisodes.set([]);
		$reelEpisode.set(null);
	}

	/** Everything before this is void, whatever it was waiting for. */
	private begin(): number {
		this.generation++;
		this.teardown();
		return this.generation;
	}

	private current(gen: number): boolean {
		return this.generation === gen;
	}

	private later(ms: number, gen: number, run: () => void) {
		const t = setTimeout(() => {
			this.timers.delete(t);
			if (this.current(gen)) run();
		}, ms);
		this.timers.add(t);
	}

	private wait(ms: number, gen: number): Promise<boolean> {
		return new Promise((resolve) => {
			setTimeout(() => resolve(this.current(gen)), ms);
		});
	}

	private listen(el: HTMLElement, event: string, gen: number, run: () => void) {
		const handler = () => {
			if (this.current(gen)) run();
		};
		el.addEventListener(event, handler);
		this.off.push(() => el.removeEventListener(event, handler));
	}

	private async authorise(gen: number, force = false): Promise<boolean> {
		const minted = await mediaToken(force);
		if (!this.current(gen)) return false;
		if (!minted.token) {
			this.fail(minted.message, minted.code);
			return false;
		}
		this.token = minted.token;
		return true;
	}

	private async describe(id: string, gen: number): Promise<boolean> {
		try {
			const detail = await authedApiFetch<ReelDetail>(
				`${REEL_PATH}/torrents/${encodeURIComponent(id)}`,
			);
			if (!this.current(gen)) return false;
			$reelName.set(detail?.name ?? null);
			const why = ended(detail);
			if (!why) return true;
			this.fail(why, detail?.state === 'Failed' ? 'download-failed' : 'reaped');
		} catch (e) {
			if (!this.current(gen)) return false;
			const status = e instanceof ApiError ? e.status : 0;
			if (status === 404) this.fail('torrent not found', 'not-found');
			else if (status === 401) this.fail('sign in to watch', 'sign-in');
			else this.fail(e instanceof Error ? e.message : String(e), 'network');
		}
		return false;
	}

	/** Asks until it is ready: a 202 means the first pieces are still coming. */
	private async poll<T>(suffix: string, gen: number): Promise<T | null> {
		let misses = 0;
		for (let attempt = 0; attempt < MAX_POLLS; attempt++) {
			let status = 0;
			try {
				const resp = await fetch(mediaUrl(this.id ?? '', suffix, null), {
					cache: 'no-store',
					headers: { Authorization: `Bearer ${this.token}` },
				});
				if (!this.current(gen)) return null;
				status = resp.status;
				if (status === 200) {
					const body = suffix.endsWith('.m3u8')
						? await resp.text()
						: await resp.json();
					return this.current(gen) ? (body as T) : null;
				}
				if (status === 422) {
					const why = (await resp.json().catch(() => null))?.error;
					if (!this.current(gen)) return null;
					this.fail(
						why ? `cannot be played: ${why}` : 'cannot be played',
						'unsupported',
					);
					return null;
				}
			} catch {
				if (!this.current(gen)) return null;
			}
			if (status === 404) {
				this.fail('this file no longer exists', 'not-found');
				return null;
			}
			if (status === 401 && !(await this.authorise(gen, true))) return null;
			if (status !== 202 && ++misses > 8) {
				this.fail(
					status
						? `the stream answered ${status}`
						: 'network error reaching reel',
					'network',
				);
				return null;
			}
			this.emit('probing', 'Preparing stream…', {
				attempt: attempt + 1,
				max: MAX_POLLS,
			});
			if (!(await this.wait(backoffMs(Math.min(attempt, 3)), gen))) return null;
		}
		this.fail('still preparing — retry in a moment', 'transcode-timeout');
		return null;
	}

	private async open(key: string, gen: number) {
		const video = this.video;
		if (!video) return;
		this.key = key;
		$reelEpisode.set(key);
		const master = await this.poll<string>(playPath(key, '/master.m3u8'), gen);
		if (master === null) return;
		const Hls = (await import('hls.js')).default;
		if (!this.current(gen)) return;
		if (Hls.isSupported()) this.attach(Hls, video, gen);
		else if (video.canPlayType(MIME)) this.attachNative(video, gen);
		else {
			this.fail('HLS is not supported in this browser', 'unsupported');
			return;
		}
		this.settle();
		this.keepToken(gen);
		this.watch(video, gen);
		void video.play().catch(() => undefined);
	}

	private attach(Hls: typeof HlsType, video: HTMLVideoElement, gen: number) {
		const patient = {
			maxTimeToFirstByteMs: 35000,
			maxLoadTimeMs: 120000,
			timeoutRetry: {
				maxNumRetry: 4,
				retryDelayMs: 500,
				maxRetryDelayMs: 4000,
			},
			// 503 is a segment still being made.
			errorRetry: {
				maxNumRetry: 8,
				retryDelayMs: 750,
				maxRetryDelayMs: 3000,
			},
		};
		const hls = new Hls({
			autoStartLoad: false,
			maxBufferLength: 45,
			maxMaxBufferLength: 90,
			backBufferLength: 60,
			maxBufferHole: 0.5,
			startPosition: this.resumeAt > 1 ? this.resumeAt : -1,
			fragLoadPolicy: { default: patient },
			playlistLoadPolicy: { default: patient },
			manifestLoadPolicy: { default: patient },
			xhrSetup: (xhr: XMLHttpRequest, url: string) => {
				xhr.open('GET', url, true);
				xhr.setRequestHeader('Authorization', `Bearer ${this.token}`);
			},
		});
		this.hls = hls;
		this.media = 'hls';
		hls.on(Hls.Events.MANIFEST_PARSED, () => {
			if (!this.current(gen)) return;
			const all = hls.levels
				.map((l, index) => ({
					index,
					label: l.name || (l.height ? `${l.height}p` : 'Audio'),
					rank: l.bitrate,
				}))
				.sort((a, b) => b.rank - a.rank);
			$reelQualities.set(all);
			const wanted = remembered('quality');
			const pinned = all.find((q) => q.label === wanted)?.index ?? null;
			$reelQuality.set(pinned);
			const first = pinned ?? pickLevel(all, null) ?? 0;
			hls.startLevel = first;
			hls.loadLevel = first;
			$reelShowing.set(first);
			hls.startLoad(this.resumeAt > 1 ? this.resumeAt : -1);
		});
		hls.on(Hls.Events.AUDIO_TRACKS_UPDATED, (_e, data) => {
			if (!this.current(gen)) return;
			const tracks = data.audioTracks.map((t, index) => ({
				index,
				label: t.name,
				lang: t.lang,
			}));
			$reelAudios.set(tracks);
			const want = pickTrack(tracks, remembered('audio'));
			const now =
				want ??
				Math.max(
					0,
					data.audioTracks.findIndex((t) => t.default),
				);
			$reelAudio.set(now);
			if (want !== null && hls.audioTrack !== want) hls.audioTrack = want;
		});
		hls.on(Hls.Events.SUBTITLE_TRACKS_UPDATED, (_e, data) => {
			if (!this.current(gen)) return;
			const tracks = data.subtitleTracks.map((t, index) => ({
				index,
				label: t.name,
				lang: t.lang,
				forced: t.forced,
			}));
			$reelSubtitles.set(tracks);
			// hls.js turns subtitles off once this handler returns.
			this.later(0, gen, () => {
				const spoken = hls.audioTracks[hls.audioTrack]?.lang;
				this.showSubtitle(
					pickSubtitle(
						tracks,
						remembered('subtitle'),
						spoken,
						navigator.languages,
					),
				);
			});
		});
		hls.on(Hls.Events.SUBTITLE_FRAG_PROCESSED, () => {
			if (this.current(gen)) this.moveCues();
		});
		hls.on(Hls.Events.LEVEL_SWITCHED, (_e, data) => {
			if (this.current(gen)) $reelShowing.set(data.level);
		});
		hls.on(Hls.Events.ERROR, (_e, data) => {
			if (!this.current(gen)) return;
			if (data.details === Hls.ErrorDetails.BUFFER_STALLED_ERROR) {
				this.stalled();
			}
			if (data.response?.code === 401) void this.authorise(gen, true);
			if (!data.fatal) return;
			if (data.type === Hls.ErrorTypes.MEDIA_ERROR) {
				if (this.tooMany()) {
					void this.giveUp(gen, 'media', 'the picture cannot be decoded');
				} else {
					hls.recoverMediaError();
				}
				return;
			}
			void this.reconnect(gen, 'network', `stream error: ${data.details}`);
		});
		hls.loadSource(
			mediaUrl(this.id ?? '', playPath(this.key ?? '', '/master.m3u8'), null),
		);
		hls.attachMedia(video);
	}

	/** iOS before MSE: the browser's own player, which picks for itself. */
	private attachNative(video: HTMLVideoElement, gen: number) {
		this.media = 'native';
		setMediaCookie(this.token);
		const at = this.resumeAt;
		if (at > 1) {
			this.listen(video, 'loadedmetadata', gen, () => {
				video.currentTime = at;
			});
		}
		this.listen(video, 'error', gen, () => {
			void this.reconnect(gen, 'media', 'playback failed');
		});
		video.src = mediaUrl(
			this.id ?? '',
			playPath(this.key ?? '', '/master.m3u8'),
			this.token,
		);
	}

	private keepToken(gen: number) {
		this.later(60000, gen, () => {
			void mediaToken().then((r) => {
				if (!this.current(gen)) return;
				if (r.token) {
					this.token = r.token;
					if (this.media === 'native') setMediaCookie(r.token);
				}
				this.keepToken(gen);
			});
		});
	}

	private settle() {
		this.settledAt = Date.now() + SETTLE_MS;
		this.stalls = 0;
	}

	private watch(video: HTMLVideoElement, gen: number) {
		this.listen(video, 'seeking', gen, () => this.settle());
		let started = false;
		this.listen(video, 'timeupdate', gen, () => {
			if (!started || video.seeking) return;
			this.resumeAt = video.currentTime;
			if (Math.abs(video.currentTime - this.droppedAt) > STEADY_SECS) {
				this.reconnects = 0;
			}
		});
		// Ready, if the browser waits for a tap before it plays.
		this.listen(video, 'canplay', gen, () => $reelState.set('hls'));
		this.listen(video, 'playing', gen, () => {
			started = true;
			$reelState.set('hls');
			this.emit('playing', 'Streaming');
		});
		this.listen(video, 'waiting', gen, () => {
			if (started && !video.paused) {
				this.emit('playing', 'Buffering…');
			}
		});
		this.listen(video, 'ended', gen, () => {
			const files = $reelEpisodes.get();
			const at = files.findIndex((f) => f.key === this.key);
			const next = at >= 0 ? files[at + 1] : undefined;
			if (next) void this.setEpisode(next.key);
		});
		// Safari can take a jump made as playback starts and then never start its
		// clock: everything says playing and nothing moves.
		let kicks = 0;
		const unstick = () => {
			const at = video.currentTime;
			this.later(800, gen, () => {
				const frozen =
					!video.paused &&
					!video.seeking &&
					!video.ended &&
					video.readyState >= 3 &&
					video.currentTime === at;
				if (!frozen || kicks >= 5) return;
				kicks++;
				video.currentTime = at + 0.05;
				unstick();
			});
		};
		this.listen(video, 'playing', gen, unstick);
		this.listen(video, 'seeked', gen, unstick);
		// A playhead that has not moved for this long is not going to.
		let last = video.currentTime;
		let still = 0;
		const check = () => {
			const idle = video.paused || video.ended || video.seeking;
			const moved = Math.abs(video.currentTime - last) > 0.05;
			last = video.currentTime;
			still = idle || moved || video.readyState >= 3 ? 0 : still + 1;
			if (still === 3) this.hls?.startLoad();
			if (still >= 9) {
				void this.reconnect(gen, 'network', 'playback stopped moving');
				return;
			}
			this.later(5000, gen, check);
		};
		this.later(5000, gen, check);
	}

	private stalled() {
		if ($reelQuality.get() !== null || Date.now() < this.settledAt) return;
		if (++this.stalls < STALLS_BEFORE_LOWER) return;
		const lower = lowerLevel($reelQualities.get(), $reelShowing.get());
		if (lower === null) return;
		this.show(lower);
		this.settle();
	}

	private show(level: number) {
		if (!this.hls) return;
		this.hls.nextLevel = level;
		$reelShowing.set(level);
	}

	private tooMany(): boolean {
		this.droppedAt = this.resumeAt;
		return ++this.reconnects > MAX_RECONNECTS;
	}

	/** Starts the same file again where it stopped. */
	private async reconnect(
		gen: number,
		code: ReelStreamErrorCode,
		reason: string,
	) {
		if (!this.current(gen) || !this.key) return;
		if (this.tooMany()) {
			await this.giveUp(gen, code, 'the stream keeps dropping');
			return;
		}
		const key = this.key;
		const attempt = this.reconnects;
		$reelState.set('reconnecting');
		this.emit('reconnecting', reason, {
			code,
			attempt,
			max: MAX_RECONNECTS,
		});
		const next = this.begin();
		if (!(await this.wait(backoffMs(attempt), next))) return;
		if (!(await this.authorise(next, true))) return;
		await this.open(key, next);
	}

	private async giveUp(
		gen: number,
		code: ReelStreamErrorCode,
		fallback: string,
	) {
		let why: string | null = null;
		try {
			why = ended(
				await authedApiFetch<ReelDetail>(
					`${REEL_PATH}/torrents/${encodeURIComponent(this.id ?? '')}`,
				),
			);
		} catch {
			void 0;
		}
		if (this.current(gen)) this.fail(why ?? fallback, code);
	}

	private teardown() {
		this.timers.forEach(clearTimeout);
		this.timers.clear();
		this.off.forEach((f) => f());
		this.off = [];
		if (this.media === 'native' && this.video) {
			this.video.removeAttribute('src');
			this.video.load();
		}
		this.media = null;
		if (this.hls) {
			try {
				this.hls.destroy();
			} catch {
				void 0;
			}
			this.hls = null;
		}
		$reelQualities.set([]);
		$reelShowing.set(null);
		$reelAudios.set([]);
		$reelSubtitles.set([]);
		$reelSubtitle.set(null);
		$reelShift.set(null);
	}

	private emit(
		stage: ReelStreamStage,
		message: string,
		extra?: {
			code?: ReelStreamErrorCode;
			attempt?: number;
			max?: number;
			fatal?: boolean;
		},
	) {
		const payload: ReelStreamPayload = {
			timestamp: Date.now(),
			id: this.id ?? '',
			stage,
			message,
			...extra,
		};
		$reelStatus.set(payload);
		try {
			DroidEvents.emit('reel-stream', payload);
		} catch {
			void 0;
		}
	}

	private fail(message: string, code: ReelStreamErrorCode = 'unknown') {
		$reelError.set(message);
		$reelState.set('error');
		this.emit('error', message, { code, fatal: true });
		try {
			addToast({
				id: `reel-${this.id ?? 'stream'}-${code}`,
				message,
				severity: 'error',
				duration: 6000,
			});
		} catch {
			void 0;
		}
		this.begin();
	}
}

function ended(d: ReelDetail | null | undefined): string | null {
	if (d?.state === 'Failed') {
		return typeof d.error === 'string' && d.error
			? `download failed: ${d.error}`
			: 'this reel failed to download';
	}
	if (d?.state === 'Reaped') {
		return 'this reel expired and was removed — re-add it to watch';
	}
	return null;
}
