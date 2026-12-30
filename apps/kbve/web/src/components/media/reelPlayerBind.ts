import { addToast } from '@kbve/droid';
import { initSupa } from '@/lib/supa';
import {
	finder,
	listen,
	scheduler,
	setHtml,
	setRows,
	setText,
} from '../dashboard/binder';
import { esc } from '../dashboard/html';
import { MAX_SHIFT, episodeLabels, shiftLabel } from './reelChoices';
import {
	NO_MARKS,
	clipFacts,
	clipGate,
	clipPath,
	clipRefusal,
	mark,
	type Marks,
} from './reelClip';
import { bindDiagnostics } from './reelDiagnostics';
import { fileRows, options } from './reelFiles';
import {
	$reelAudio,
	$reelAudios,
	$reelEpisode,
	$reelEpisodes,
	$reelQualities,
	$reelQuality,
	$reelShift,
	$reelShowing,
	$reelSubtitle,
	$reelSubtitles,
	ReelPlayer,
} from './reelPlayer';
import {
	$reelError,
	$reelName,
	$reelNotice,
	$reelSelectedId,
	$reelState,
	$reelStatus,
	archiveDownloadHref,
	clipDownloadHref,
	fetchReelFiles,
	fileDownloadHref,
	formatBytes,
	formatExpiry,
	ReelFilesNotReady,
	type ReelFileListing,
} from './reelService';

const STATE_LABEL: Record<string, string> = {
	idle: 'Ready',
	loading: 'Loading…',
	probing: 'Preparing stream…',
	hls: 'Playing',
	reconnecting: 'Reconnecting…',
	error: 'Error',
};

/** A listing asked for while the torrent still downloads is asked again this often. */
const NOT_READY_POLL_MS = 5000;

const param = (name: string) => new URLSearchParams(location.search).get(name);

/** Fills a picker when what it offers changes, so an open one keeps its place. */
function fill(select: HTMLSelectElement, html: string, value: string) {
	if (select.dataset.offer !== html) {
		select.dataset.offer = html;
		setHtml(select, html);
	}
	if (select.value !== value) select.value = value;
}

/** The reel player: the stage, its choices, the files and the activity log. */
export function bindReelPlayer(root: HTMLElement): () => void {
	const $ = finder(root);
	const video = $<HTMLVideoElement>('video')!;
	const cell = $<HTMLElement>('[data-pl-cell]')!;
	const player = new ReelPlayer();
	const off = new AbortController();
	const signal = off.signal;

	let theater = false;
	let listing: ReelFileListing | null = null;
	let notReady: string | null = null;
	let filesError: string | null = null;
	let loading = false;
	let busy: string | null = null;
	let poll: ReturnType<typeof setInterval> | null = null;
	let marks: Marks = NO_MARKS;
	const gate = clipGate(() => paint());

	function setTheater(on: boolean) {
		if (theater === on) return;
		theater = on;
		document.body.style.overflow = on ? 'hidden' : '';
		document.body.classList.toggle('reel-theater-active', on);
		paint();
	}

	const paint = scheduler(() => {
		const state = $reelState.get();
		const status = $reelStatus.get();
		const id = $reelSelectedId.get();
		const error = $reelError.get();
		const name = $reelName.get();
		const busyStream =
			state === 'loading' || state === 'probing' || state === 'reconnecting';
		const playing = state === 'hls';
		const reconnecting = state === 'reconnecting';

		cell.classList.toggle('rl-stage--theater', theater);
		const th = $<HTMLElement>('[data-act=theater]')!;
		th.hidden = !id;
		th.setAttribute('aria-pressed', String(theater));
		th.title = theater ? 'Exit theater (Esc)' : 'Theater mode';
		setText(th, theater ? 'Exit theater' : 'Theater');

		// Reconnects keep the picture: a full overlay for every retry made a flapping stream flicker.
		const message = status?.message === 'Streaming' ? null : status?.message;
		const badge = playing || reconnecting ? message : null;
		const b = $<HTMLElement>('[data-pl-badge]')!;
		b.hidden = !badge;
		b.classList.toggle('reel-player__badge--warn', reconnecting);
		setText($('[data-pl-badge-text]'), badge ?? '');
		setText(
			$('[data-pl-badge-count]'),
			reconnecting && status?.attempt && status?.max
				? `${status.attempt}/${status.max}`
				: '',
		);

		$<HTMLElement>('[data-pl-overlay]')!.hidden = playing || reconnecting;
		setText($('[data-pl-o-state]'), STATE_LABEL[state] ?? state);
		const show = (
			sel: string,
			text: string | null | undefined,
			when = true,
		) => {
			const el = $<HTMLElement>(sel)!;
			el.hidden = !when || !text;
			setText(el, text ?? '');
		};
		show('[data-pl-o-name]', name);
		show('[data-pl-o-error]', error, state === 'error');
		show('[data-pl-o-status]', status?.message, state !== 'error');
		$<HTMLElement>('[data-pl-o-pick]')!.hidden = !!id;
		const play = $<HTMLButtonElement>('[data-act=play]')!;
		play.hidden = !(state === 'error' || (id && !busyStream));
		play.disabled = !id;
		setText(play, state === 'error' ? 'Retry' : 'Play');
		show('[data-pl-notice]', $reelNotice.get());

		const episodes = $reelEpisodes.get();
		const qualities = $reelQualities.get();
		const audios = $reelAudios.get();
		const subtitles = $reelSubtitles.get();
		const subtitle = $reelSubtitle.get();
		const shift = $reelShift.get();
		const any =
			episodes.length > 1 ||
			qualities.length > 1 ||
			audios.length > 1 ||
			subtitles.length > 0;
		$<HTMLElement>('[data-pl-choices-empty]')!.hidden = any;
		$<HTMLElement>('[data-pl-choices]')!.hidden = !any;
		const pick = (
			wrap: string,
			select: string,
			shown: boolean,
			html: string,
			value: string,
		) => {
			$<HTMLElement>(wrap)!.hidden = !shown;
			if (shown) fill($<HTMLSelectElement>(select)!, html, value);
		};
		const labels = episodeLabels(episodes.map((e) => e.name));
		pick(
			'[data-pl-ep-wrap]',
			'[data-pl-ep]',
			episodes.length > 1,
			episodes
				.map(
					(e, i) => `<option value="${esc(e.key)}">${esc(labels[i])}</option>`,
				)
				.join(''),
			$reelEpisode.get() ?? '',
		);
		const quality = $reelQuality.get();
		const on = qualities.find((q) => q.index === $reelShowing.get())?.label;
		pick(
			'[data-pl-q-wrap]',
			'[data-pl-q]',
			qualities.length > 1,
			options(qualities, quality === null && on ? `Auto (${on})` : 'Auto'),
			quality === null ? '' : String(quality),
		);
		pick(
			'[data-pl-a-wrap]',
			'[data-pl-a]',
			audios.length > 1,
			options(audios),
			String($reelAudio.get()),
		);
		pick(
			'[data-pl-s-wrap]',
			'[data-pl-s]',
			subtitles.length > 0,
			options(subtitles, 'Off'),
			subtitle === null ? '' : String(subtitle),
		);
		const sync = $<HTMLElement>('[data-pl-sync]')!;
		sync.hidden = subtitle === null || shift === null;
		if (shift !== null) {
			setText($('[data-pl-shift]'), `Timing ${shiftLabel(shift)}`);
			for (const btn of root.querySelectorAll<HTMLButtonElement>(
				'[data-shift]',
			)) {
				const by = Number(btn.dataset.shift);
				btn.disabled =
					by === 0
						? shift === 0
						: Math.abs(shift) >= MAX_SHIFT &&
							Math.sign(by) === Math.sign(shift);
			}
		}

		const episode = $reelEpisode.get();
		$<HTMLElement>('[data-pl-clip]')!.hidden = !id || !episode;
		const facts = clipFacts(marks);
		for (const b of root.querySelectorAll<HTMLButtonElement>('[data-clip]'))
			b.disabled =
				b.dataset.clip === 'save' ? !facts.ready || gate.shut() : !playing;
		setText($('[data-clip=save]'), gate.shut() ? 'Preparing…' : 'Save clip');
		setText($('[data-pl-clip-note]'), facts.note);

		const zip = $<HTMLButtonElement>('[data-pl-zip]')!;
		zip.hidden = !listing?.files.length;
		zip.disabled = busy === 'archive';
		if (listing)
			setText(
				zip,
				busy === 'archive'
					? 'Preparing…'
					: `Download all, ${formatBytes(listing.total_bytes)}`,
			);
		const expiry = listing ? formatExpiry(listing.expires_at) : null;
		setText(
			$('[data-pl-files-note]'),
			!id
				? 'Pick a reel in the library to list its files.'
				: loading && !listing && !notReady
					? 'Listing files…'
					: (notReady ??
						(listing && listing.files.length === 0
							? 'This reel has no files on disk.'
							: expiry || 'Free to download while cached.')),
		);
		show('[data-pl-files-error]', filesError);
		const list = $<HTMLElement>('[data-pl-files-list]')!;
		list.hidden = !listing?.files.length;
		setRows(list, listing ? fileRows(listing, busy) : '');
	});

	async function list(id: string) {
		loading = true;
		paint();
		try {
			const l = await fetchReelFiles(id);
			if (id !== $reelSelectedId.get()) return;
			listing = l;
			notReady = null;
			filesError = null;
		} catch (e) {
			if (id !== $reelSelectedId.get()) return;
			listing = null;
			notReady = e instanceof ReelFilesNotReady ? e.message : null;
			filesError = notReady
				? null
				: e instanceof Error
					? e.message
					: 'could not list files';
		} finally {
			loading = false;
			if (poll) clearInterval(poll);
			poll = notReady
				? setInterval(() => void list(id), NOT_READY_POLL_MS)
				: null;
			paint();
		}
	}

	/** The href carries a short-lived media token, so it is minted per click. */
	async function download(
		key: string,
		href: () => Promise<string>,
		filename: string,
	): Promise<boolean> {
		busy = key;
		paint();
		try {
			const a = document.createElement('a');
			a.href = await href();
			a.download = filename;
			a.rel = 'noopener';
			document.body.appendChild(a);
			a.click();
			a.remove();
			return true;
		} catch (e) {
			addToast({
				id: `reel-download-${key}`,
				message: e instanceof Error ? e.message : 'download failed',
				severity: 'error',
				duration: 6000,
			});
			return false;
		} finally {
			busy = null;
			paint();
		}
	}

	root.addEventListener(
		'click',
		(e) => {
			const el = e.target as Element;
			const act = el.closest<HTMLElement>('[data-act]')?.dataset.act;
			const id = $reelSelectedId.get();
			if (act === 'theater') return setTheater(!theater);
			if (act === 'play' && id) {
				if ($reelState.get() === 'error') void player.retry();
				else void player.start(video, id);
				return;
			}
			const clip = el.closest<HTMLElement>('[data-clip]')?.dataset.clip;
			const key = $reelEpisode.get();
			if (clip === 'from' || clip === 'to') {
				marks = mark(marks, clip, video.currentTime);
				return paint();
			}
			if (clip === 'save' && id && key) {
				const audio = $reelAudios.get().length ? $reelAudio.get() : null;
				const path = clipPath(key, marks, audio);
				const ask = async () => {
					const href = await clipDownloadHref(id, path);
					const asked = await fetch(href, { method: 'HEAD' });
					if (asked.status !== 200) throw new Error(clipRefusal(asked.status));
					return href;
				};
				return void gate.pass(() => download('clip', ask, ''));
			}
			const shift = el.closest<HTMLElement>('[data-shift]');
			if (shift) return player.shiftSubtitles(Number(shift.dataset.shift));
			if (!listing) return;
			const l = listing;
			if (el.closest('[data-pl-zip]'))
				return void download(
					'archive',
					() => archiveDownloadHref(l.id),
					l.archive_name,
				);
			const file = el.closest<HTMLElement>('[data-file]');
			const f =
				file && l.files.find((x) => x.index === Number(file.dataset.file));
			if (f)
				void download(
					`f${f.index}`,
					() => fileDownloadHref(l.id, f.index),
					f.name.split('/').pop() ?? f.name,
				);
		},
		{ signal },
	);
	root.addEventListener(
		'change',
		(e) => {
			const el = e.target as HTMLSelectElement;
			const v = el.value;
			const n = v === '' ? null : Number(v);
			if (el.matches('[data-pl-ep]')) void player.setEpisode(v);
			else if (el.matches('[data-pl-q]')) player.setQuality(n);
			else if (el.matches('[data-pl-a]')) player.setAudio(Number(v));
			else if (el.matches('[data-pl-s]')) player.setSubtitle(n);
		},
		{ signal },
	);
	const MARK_KEYS: Record<string, string> = { i: 'from', o: 'to' };
	window.addEventListener(
		'keydown',
		(e) => {
			if (e.key === 'Escape') return setTheater(false);
			const which = MARK_KEYS[e.key.toLowerCase()];
			if (!which || e.metaKey || e.ctrlKey || e.altKey) return;
			if (
				(e.target as Element | null)?.closest?.(
					'input,select,textarea,[contenteditable]',
				)
			)
				return;
			const b = $<HTMLButtonElement>(`[data-clip=${which}]`);
			if (b && !b.disabled && !b.closest('[hidden]')) {
				e.preventDefault();
				b.click();
			}
		},
		{ signal },
	);

	// A shared /media/reel/?id=… binds on load; playback there may still want a tap.
	const unselect = $reelSelectedId.subscribe((id) => {
		if (poll) clearInterval(poll);
		poll = null;
		listing = null;
		notReady = null;
		filesError = null;
		marks = NO_MARKS;
		if (id) {
			const shared = param('id') === id ? param('file') : null;
			void player.start(video, id, shared ?? undefined);
			video.scrollIntoView({ behavior: 'smooth', block: 'center' });
			void list(id);
		}
		paint();
	});
	// The session must be back before a media token can be asked for.
	const linkId = param('id');
	let gone = false;
	if (linkId)
		void initSupa()
			.catch(() => {})
			.then(() => !gone && $reelSelectedId.set(linkId));

	const unepisode = $reelEpisode.listen((key) => {
		marks = NO_MARKS;
		if (!key) return;
		const url = new URL(location.href);
		url.searchParams.set('file', key);
		history.replaceState(null, '', url);
	});
	const unlisten = listen(
		[
			$reelState,
			$reelStatus,
			$reelError,
			$reelName,
			$reelNotice,
			$reelEpisodes,
			$reelEpisode,
			$reelQualities,
			$reelQuality,
			$reelShowing,
			$reelAudios,
			$reelAudio,
			$reelSubtitles,
			$reelSubtitle,
			$reelShift,
		],
		paint,
	);
	const diag = $<HTMLElement>('[data-reel-diag]');
	const undiag = diag ? bindDiagnostics(diag) : () => {};
	paint();

	return () => {
		gone = true;
		off.abort();
		unselect();
		unepisode();
		unlisten();
		undiag();
		if (poll) clearInterval(poll);
		gate.dispose();
		setTheater(false);
		player.stop();
	};
}
