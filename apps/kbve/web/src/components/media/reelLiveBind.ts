import {
	$auth,
	$isStaff,
	DroidEvents,
	type ReelStreamPayload,
} from '@kbve/droid';
import { initSupa } from '@/lib/supa';
import {
	finder,
	listen,
	scheduler,
	setRows,
	setText,
} from '../dashboard/binder';
import { bindDiagnostics } from './reelDiagnostics';
import { after, buildQueue, queueRows } from './reelLive';
import {
	$reelError,
	$reelList,
	$reelListError,
	$reelNotice,
	$reelState,
	$reelStatus,
	formatBytes,
	refreshReelList,
} from './reelService';
import { ReelPlayer } from './reelPlayer';
import {
	followsTwitch,
	setFollowsTwitch,
	watchTwitch,
	type TwitchWatch,
} from './twitchLive';

const POLL_MS = 15000;
/** A reel that errors for good is passed over after this, so a blip is not skipped at once. */
const ERROR_ADVANCE_MS = 4000;
/** Every reel erroring in a row: rest this long, refresh the list, start again from the top. */
const LOOP_COOLDOWN_MS = 30000;

/** The live channel: finished reels back to back, tuned in by itself, muted until a tap. */
export function bindReelLive(root: HTMLElement): () => void {
	const $ = finder(root);
	const video = $<HTMLVideoElement>('video')!;
	const stage = $<HTMLElement>('[data-live-stage]')!;
	const cell = $<HTMLElement>('[data-live-cell]')!;
	const twitchHost = $<HTMLElement>('[data-live-twitch]')!;
	const follow = $<HTMLInputElement>('[data-live-follow]')!;
	follow.checked = followsTwitch();
	const player = new ReelPlayer();

	let started = false;
	let nowId: string | null = null;
	let theater = false;
	let muted = true;
	let streak = 0;
	let loop: ReturnType<typeof setTimeout> | null = null;
	let poll: ReturnType<typeof setInterval> | null = null;
	let twitch: TwitchWatch | null = null;
	let live = false;

	const queue = () => buildQueue($reelList.get());

	function onAir(on: boolean) {
		if (live === on) return;
		live = on;
		if (on) video.pause();
		else if (started) void video.play().catch(() => undefined);
		paint();
	}

	function watch(on: boolean) {
		if (on && !twitch) {
			twitch = watchTwitch(twitchHost, onAir);
			twitch.setMuted(muted);
		} else if (!on && twitch) {
			twitch.stop();
			twitch = null;
			onAir(false);
		}
	}

	function tune(id: string) {
		if (live) {
			follow.checked = false;
			watch(false);
		}
		started = true;
		nowId = id;
		video.muted = muted;
		void player.start(video, id);
		paint();
	}

	function advance() {
		const next = after(queue(), nowId);
		if (next) tune(next.id);
	}

	function setTheater(on: boolean) {
		if (theater === on) return;
		theater = on;
		document.body.style.overflow = on ? 'hidden' : '';
		document.body.classList.toggle('reel-theater-active', on);
		paint();
	}

	const paint = scheduler(() => {
		const q = queue();
		const staff = $isStaff.get();
		if (staff && q.length && !live) {
			if (!started) return tune(q[0].id);
			if (nowId && !q.some((t) => t.id === nowId)) return tune(q[0].id);
			if (!nowId) return tune(q[0].id);
		}
		const at = q.findIndex((t) => t.id === nowId);
		const now = at >= 0 ? q[at] : null;
		const upNext = at >= 0 ? q.slice(at + 1) : q;
		const state = $reelState.get();
		const playing = state === 'hls' || live;
		const status = $reelStatus.get();

		cell.classList.toggle('rl-stage--theater', theater);
		twitchHost.toggleAttribute('data-on', live);
		$<HTMLElement>('[data-live-twitch-note]')!.hidden = !live;
		const unmute = $<HTMLElement>('[data-act=unmute]')!;
		unmute.hidden = !(playing && muted);
		const th = $<HTMLElement>('[data-act=theater]')!;
		th.hidden = !started && !live;
		th.setAttribute('aria-pressed', String(theater));
		th.title = theater ? 'Exit theater (Esc)' : 'Theater mode';
		setText(th, theater ? 'Exit theater' : 'Theater');

		$<HTMLElement>('[data-live-overlay]')!.hidden = playing;
		const tone = $auth.get().tone;
		setText(
			$('[data-live-o-title]'),
			!started
				? 'KBVE Channel'
				: state === 'error'
					? 'Off air, skipping to next…'
					: state === 'reconnecting'
						? 'Reconnecting…'
						: 'Tuning in…',
		);
		setText(
			$('[data-live-o-meta]'),
			!started
				? !staff
					? tone === 'loading' || tone === 'auth'
						? 'Checking access…'
						: 'Sign in with a staff account to watch the channel.'
					: q.length
						? 'Tuning in…'
						: 'Waiting for content. The channel starts on its own when a reel is ready.'
				: (now?.name ?? ''),
		);
		const retry = $<HTMLElement>('[data-live-o-retry]')!;
		retry.hidden = !started || state !== 'reconnecting';
		setText(
			retry,
			`${status?.message ?? 'Stream interrupted'}${status?.attempt && status?.max ? `, attempt ${status.attempt}/${status.max}` : ''}`,
		);
		const err = $<HTMLElement>('[data-live-o-error]')!;
		const error = $reelError.get();
		err.hidden = !started || state !== 'error' || !error;
		setText(err, error ?? '');
		$<HTMLElement>('[data-live-o-skip]')!.hidden =
			!started || state !== 'error';

		setText(
			$('[data-live-now]'),
			live ? 'KBVE, live on Twitch' : (now?.name ?? 'Nothing airing'),
		);
		setText(
			$('[data-live-size]'),
			now && !live ? (now.size ? formatBytes(now.size) : '—') : '',
		);
		$<HTMLButtonElement>('[data-live-skip]')!.disabled = q.length < 2;
		setText($('[data-live-count]'), String(upNext.length));
		const listError = $reelListError.get();
		const le = $<HTMLElement>('[data-live-list-error]')!;
		le.hidden = !listError;
		setText(le, listError ?? '');
		$<HTMLElement>('[data-live-empty]')!.hidden =
			upNext.length > 0 || !!listError;
		setRows($('[data-live-queue]')!, queueRows(upNext));
		const notice = $reelNotice.get();
		const n = $<HTMLElement>('[data-live-notice]')!;
		n.hidden = !notice;
		setText(n, notice ?? '');
	});

	const off = new AbortController();
	const signal = off.signal;
	video.addEventListener('ended', () => !live && advance(), { signal });
	follow.addEventListener(
		'change',
		() => {
			setFollowsTwitch(follow.checked);
			watch(follow.checked && $isStaff.get());
		},
		{ signal },
	);
	root.addEventListener(
		'click',
		(e) => {
			const el = e.target as Element;
			const tuneTo = el.closest<HTMLElement>('[data-tune]');
			if (tuneTo) return tune(tuneTo.dataset.tune!);
			const act = el.closest<HTMLElement>('[data-act]')?.dataset.act;
			if (act === 'skip') advance();
			else if (act === 'theater') setTheater(!theater);
			else if (act === 'unmute') {
				// The first real gesture: ride it into fullscreen for a lean-back stream.
				muted = false;
				twitch?.setMuted(false);
				video.muted = false;
				if (!live) void video.play().catch(() => undefined);
				if (!document.fullscreenElement)
					void stage.requestFullscreen?.().catch(() => setTheater(true));
				paint();
			}
		},
		{ signal },
	);
	window.addEventListener(
		'keydown',
		(e) => e.key === 'Escape' && setTheater(false),
		{
			signal,
		},
	);

	const heard = (p: ReelStreamPayload) => {
		if (!started || live) return;
		if (p.stage === 'playing') {
			streak = 0;
			return;
		}
		if (p.stage !== 'error' || !p.fatal) return;
		if (loop) clearTimeout(loop);
		if (streak < Math.max(1, queue().length)) {
			streak += 1;
			loop = setTimeout(advance, ERROR_ADVANCE_MS);
		} else {
			streak = 0;
			loop = setTimeout(() => {
				void refreshReelList();
				advance();
			}, LOOP_COOLDOWN_MS);
		}
	};
	DroidEvents.on('reel-stream', heard);

	const unstaff = $isStaff.subscribe((staff) => {
		if (poll) clearInterval(poll);
		poll = null;
		watch(staff && follow.checked);
		if (!staff) return;
		void refreshReelList();
		poll = setInterval(() => void refreshReelList(), POLL_MS);
	});
	const unlisten = listen(
		[
			$reelList,
			$reelListError,
			$reelState,
			$reelError,
			$reelNotice,
			$reelStatus,
			$auth,
			$isStaff,
		],
		paint,
	);
	const diag = $<HTMLElement>('[data-reel-diag]');
	const undiag = diag ? bindDiagnostics(diag) : () => {};
	void initSupa().catch(() => {});
	paint();

	return () => {
		off.abort();
		DroidEvents.off('reel-stream', heard);
		unstaff();
		unlisten();
		undiag();
		if (poll) clearInterval(poll);
		if (loop) clearTimeout(loop);
		setTheater(false);
		twitch?.stop();
		player.stop();
	};
}
