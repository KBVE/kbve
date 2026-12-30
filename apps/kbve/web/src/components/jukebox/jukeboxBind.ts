import { $isStaff } from '@kbve/droid';
import { finder, scheduler, setRows, setText } from '../dashboard/binder';
import { esc } from '../dashboard/html';
import type { AmbientHandle, AmbientMode } from './ambient';
import type { DeckState } from './deck';
import { MediaDeck } from './media';
import { Mixer, START_MS, type Snapshot } from './mixer';
import { leftPlaying, readNow, Share } from './now';
import { Order, type Mode } from './order';
import {
	clock,
	find,
	start,
	step,
	trackAt,
	type Genre,
	type Place,
} from './queue';
import { loadReelGenre, reelUrl } from './reel';
import {
	keepBalance,
	keepDuck,
	keepFade,
	keepMode,
	keepVolume,
	storedBalance,
	storedDuck,
	storedFade,
	storedMode,
	storedVolume,
} from './settings';
import { SwitchDeck } from './switch';
import {
	forgetWatched,
	keepWatched,
	mix,
	parseVideo,
	readWatched,
	type Watched,
} from './watch';
import { YouTubeDeck } from './youtube';

function setParam(key: string, value: string | null) {
	const url = new URL(location.href);
	if (value === null) url.searchParams.delete(key);
	else url.searchParams.set(key, value);
	history.replaceState(null, '', url);
}

const rowsFor = (g: Genre, gi: number) =>
	g.tracks
		.map(
			(t, i) =>
				`<li class="rl-row jb-row"><span class="jb-row__n">${i + 1}</span><span class="rl-row__name">${esc(t.title)}</span><button type="button" class="bd-btn" aria-pressed="false" data-act="pick" data-g="${gi}" data-t="${i}">Play</button></li>`,
		)
		.join('');

/** The jukebox page: its markup is written at build time, this only plays and patches it. */
export function bindJukebox(root: HTMLElement): () => void {
	const $ = finder(root);
	const all = <T extends Element>(s: string) => [
		...root.querySelectorAll<T>(s),
	];
	const field = <T extends HTMLElement>(s: string) => $<T>(s)!;

	const base = JSON.parse(
		$('[data-jb-genres]')?.textContent ?? '[]',
	) as Genre[];
	let genres = base;
	const q = new URLSearchParams(location.search);
	const popout = q.has('popout');

	let place: Place = { genre: 0, track: 0 };
	let snap: Snapshot | null = null;
	let started = false;
	let stalled = false;
	let mixer: Mixer | null = null;
	let share: Share | null = null;
	let volume = storedVolume();
	let fade = storedFade();
	let mode: Mode = storedMode();
	let balance = storedBalance();
	let duck = storedDuck();
	let pixel = 1;
	let ambient: AmbientHandle | null = null;
	let watching: Watched | null = null;
	let watchState: DeckState = 'idle';
	let watchDeck: YouTubeDeck | null = null;
	let recent = readWatched();
	let linkError = '';
	let dragging = false;
	let shownTrack = '';
	let linked = '';
	let levels = { music: -1, watch: -1 };
	const timers: ReturnType<typeof setInterval>[] = [];
	const off = new AbortController();
	const on = <K extends keyof HTMLElementEventMap>(
		type: K,
		fn: (e: HTMLElementEventMap[K]) => void,
		opts: AddEventListenerOptions = {},
	) => root.addEventListener(type, fn, { ...opts, signal: off.signal });

	const slots = all<HTMLElement>('[data-jb-slot]');
	const decks = all<HTMLElement>('.jb-deck');
	const seek = field<HTMLInputElement>('[data-jb-seek]');
	const link = field<HTMLInputElement>('[data-jb-link]');

	const state = (): DeckState => snap?.state ?? 'idle';
	const track = () => trackAt(genres, place);

	const paint = scheduler(() => {
		const t = track();
		const g = genres[place.genre];
		const s = state();
		const playing = s === 'playing';
		const front = snap?.front ?? 0;
		const time = snap?.time ?? 0;
		const length = snap?.length ?? 0;
		if (s === 'playing') stalled = false;

		const stage = field('[data-jb-stage]');
		stage.toggleAttribute('data-watching', !!watching);
		$('.jb-watch')?.setAttribute('aria-hidden', String(!watching));
		const card = field('[data-jb-reelcard]');
		card.hidden = t?.source !== 'reel';
		setText($('[data-jb-reel-title]'), t?.source === 'reel' ? t.title : '');
		decks.forEach((d, i) => {
			d.toggleAttribute('data-front', i === front);
			d.setAttribute('aria-hidden', String(i !== front));
		});
		const px = field('[data-jb-pixel]');
		px.style.setProperty('--jb-pixel', String(pixel));
		px.style.setProperty('--jb-fade', `${snap?.fading || 0.4}s`);
		px.toggleAttribute('data-pixel', pixel > 1);

		const overlay = field('[data-jb-overlay]');
		overlay.hidden = started && s !== 'error' && !stalled;
		setText($('[data-jb-o-title]'), t?.title ?? 'Nothing to play');
		setText(
			$('[data-jb-o-meta]'),
			s === 'error'
				? 'Skipping a track that would not play here.'
				: `${g?.title ?? ''}, from ${t?.source === 'reel' ? 'Reel' : 'YouTube'}`,
		);
		setText(
			$('[data-act=start]'),
			s === 'error' ? 'Skip it' : stalled ? 'Resume' : 'Play',
		);

		setText($('[data-jb-genre]'), g?.title ?? '');
		setText($('[data-jb-title]'), t?.title ?? '');
		setText($('[data-jb-time]'), clock(time));
		setText($('[data-jb-length]'), clock(length));
		seek.max = String(length || 1);
		seek.disabled = !started || !length;
		if (!dragging) seek.value = String(Math.min(time, length || 1));

		for (const a of ['back', 'fwd'])
			field<HTMLButtonElement>(`[data-act=${a}]`).disabled = !started;
		const play = field<HTMLButtonElement>('[data-act=toggle]');
		setText(play, playing ? 'Pause' : 'Play');
		play.setAttribute('aria-pressed', String(playing));
		play.disabled = !t;

		field<HTMLButtonElement>('[data-jb-link-go]').disabled = !link.value.trim();
		const err = field('[data-jb-link-error]');
		err.hidden = !linkError;
		setText(err, linkError);
		link.setAttribute('aria-invalid', String(!!linkError));
		if (linkError) link.setAttribute('aria-describedby', 'jb-watch-error');
		else link.removeAttribute('aria-describedby');

		field('[data-jb-watching]').hidden = !watching;
		setText($('[data-jb-watch-title]'), watching?.title || 'Loading…');
		setText(
			$('[data-jb-balance-label]'),
			`Balance: ${balance === 50 ? 'both full' : balance < 50 ? 'more video' : 'more music'}`,
		);
		field('[data-jb-recent]').hidden = !!watching || !recent.length;
		setRows(
			field('[data-jb-recent-list]'),
			recent
				.map(
					(w) =>
						`<li><button type="button" class="jb-recent__open" data-act="rewatch" data-id="${w.id}" data-at="${w.at}"><span>${esc(w.title || w.id)}</span>${w.at > 0 ? `<span class="jb-recent__at">${clock(w.at)}</span>` : ''}</button><button type="button" class="jb-recent__drop" data-act="forget" data-id="${w.id}" aria-label="Forget ${esc(w.title || w.id)}">&times;</button></li>`,
				)
				.join(''),
		);

		const pick = field<HTMLSelectElement>('[data-jb-genre-pick]');
		if (pick.options.length !== genres.length) {
			const g2 = genres[genres.length - 1];
			pick.add(
				new Option(
					`${g2.title} (${g2.tracks.length})`,
					String(genres.length - 1),
				),
			);
		}
		pick.value = String(place.genre);
		setText($('[data-jb-volume-label]'), `Volume ${volume}`);
		setText(
			$('[data-jb-pixel-label]'),
			`Pixels ${pixel === 1 ? 'off' : `${pixel}×`}`,
		);

		setText($('[data-jb-list-title]'), g?.title ?? '');
		setText($('[data-jb-list-count]'), `${g?.tracks.length ?? 0} tracks`);
		all<HTMLElement>('[data-jb-list]').forEach((ol) => {
			const gi = Number(ol.dataset.jbList);
			ol.hidden = gi !== place.genre;
			if (gi !== place.genre) return;
			[...ol.children].forEach((li, i) => {
				const here = i === place.track;
				li.toggleAttribute('data-here', here);
				const b = li.querySelector('button');
				if (!b) return;
				setText(b, here && playing ? 'Playing' : 'Play');
				b.setAttribute('aria-pressed', String(here && playing));
			});
		});

		const want = mix(
			volume,
			watching ? balance : 100,
			duck,
			!!watching && watchState === 'playing',
		);
		if (want.music !== levels.music || want.watch !== levels.watch) {
			levels = want;
			mixer?.setVolume(want.music);
			watchDeck?.setVolume(want.watch);
		}

		if (t && started && t.id !== linked) {
			linked = t.id;
			setParam('yt', t.id);
		}
		if (t && t.id !== shownTrack) {
			shownTrack = t.id;
			const ms = navigator.mediaSession;
			if (ms)
				ms.metadata = new MediaMetadata({
					title: t.title,
					artist: g?.title ?? '',
					album: 'KBVE Jukebox',
				});
		}
		if (snap && t)
			share?.report({
				id: t.id,
				title: t.title,
				genre: g?.title ?? '',
				at: Math.floor(snap.time),
				playing,
			});
	});

	/** Made as the pointer nears Play, so the click itself starts the sound and
	 * primes the second deck: Safari plays only what a click starts. */
	function warm(): Mixer {
		if (mixer) return mixer;
		const reel = genres.some((g) => g.tracks.some((t) => t.source === 'reel'));
		const m = new Mixer(
			genres,
			slots.map(
				(el) =>
					new SwitchDeck(
						el,
						{
							youtube: (h) => new YouTubeDeck(h, volume),
							reel: (h) => new MediaDeck(h, volume, reelUrl),
						},
						reel ? ['youtube', 'reel'] : ['youtube'],
					),
			) as [SwitchDeck, SwitchDeck],
			new Order(genres, mode),
			{
				volume,
				fade,
				onChange: (s) => {
					snap = s;
					place = s.place;
					paint();
				},
			},
		);
		mixer = m;
		return m;
	}

	function startPlaying(m: Mixer, at: Place, from = 0) {
		m.begin(at, from);
		started = true;
		levels = { music: -1, watch: -1 };
		timers.push(setInterval(() => m.tick(), 250));
		share = new Share({
			popout,
			onTook: () => mixer?.pause(),
			onCmd: (c) => (c === 'toggle' ? toggle() : skip(c === 'next' ? 1 : -1)),
		});
	}

	function begin() {
		if (started || !track()) return;
		startPlaying(warm(), place);
		paint();
	}

	function toggle() {
		if (!started) return begin();
		mixer?.toggle();
	}

	function skip(by: 1 | -1) {
		if (!started) {
			place = step(genres, place, by);
			return paint();
		}
		if (by === 1) mixer?.next();
		else mixer?.prev();
	}

	function pick(at: Place) {
		if (started) mixer?.jump(at);
		else {
			place = at;
			paint();
		}
	}

	function warmWatch(): YouTubeDeck {
		if (watchDeck) return watchDeck;
		const d = new YouTubeDeck(field('[data-jb-watch-slot]'), 0, {
			controls: true,
		});
		d.onState((s) => {
			watchState = s;
			if (s === 'error' && watching) {
				linkError = 'YouTube will not play that video here.';
				recent = forgetWatched(watching.id);
				watching = null;
			}
			paint();
		});
		watchDeck = d;
		return d;
	}

	/** A video over the music, from where it was last left unless the link says. */
	function openWatch(id: string, at: number, play: boolean) {
		const d = warmWatch();
		const known = readWatched().find((w) => w.id === id);
		const from = at || known?.at || 0;
		d.load({ id }, play, from);
		linkError = '';
		watchState = 'loading';
		watching = { id, title: known?.title ?? '', at: from };
		recent = keepWatched(watching);
		levels = { music: -1, watch: -1 };
		setParam('wt', null);
		setParam('watch', id);
		paint();
	}

	function watchNow(): Watched | null {
		if (!watchDeck || !watching) return watching;
		const w = {
			id: watching.id,
			title: watchDeck.title() || watching.title,
			at: Math.floor(watchDeck.time()) || watching.at,
		};
		recent = keepWatched(w);
		watching = w;
		return w;
	}

	function popOut() {
		const t = track();
		if (!t) return;
		const seen = watchNow();
		const url =
			`/media/music/?popout&yt=${t.id}&t=${Math.floor(snap?.time ?? 0)}` +
			(seen ? `&watch=${seen.id}&wt=${seen.at}` : '');
		if (!window.open(url, 'kbve-jukebox', 'popup,width=480,height=800')) return;
		mixer?.pause();
		watchDeck?.pause();
	}

	async function setAmbient(next: AmbientMode) {
		ambient?.stop();
		ambient = null;
		const host = field('[data-jb-ambient]');
		host.hidden = next === 'off';
		if (next === 'off') return;
		const accent =
			getComputedStyle(document.documentElement)
				.getPropertyValue('--sl-color-accent')
				.trim() || '#a78bfa';
		const { startAmbient } = await import('./ambient');
		ambient = startAmbient(host, next, accent, volume);
	}

	const warmers = '[data-act=start], [data-act=toggle]';
	const watchWarmers = '[data-jb-link], [data-act=rewatch]';
	const near = (e: Event) => {
		const el = e.target as Element;
		if (!started && el.closest?.(warmers)) warm();
		if (el.closest?.(watchWarmers)) warmWatch();
	};
	on('pointerover', near);
	on('focusin', near);
	on('touchstart', near, { passive: true });

	on('click', (e) => {
		const b = (e.target as Element).closest<HTMLElement>('[data-act]');
		if (!b) return;
		const act = b.dataset.act;
		if (act === 'start') {
			if (state() === 'error') skip(1);
			else if (stalled) {
				mixer?.resume();
				stalled = false;
				paint();
			} else begin();
		} else if (act === 'toggle') toggle();
		else if (act === 'prev') skip(-1);
		else if (act === 'next') skip(1);
		else if (act === 'back' || act === 'fwd') {
			const len = snap?.length || Infinity;
			const by = act === 'back' ? -10 : 10;
			mixer?.seek(Math.max(0, Math.min(len, (snap?.time ?? 0) + by)));
		} else if (act === 'pick')
			pick({ genre: Number(b.dataset.g), track: Number(b.dataset.t) });
		else if (act === 'popout') popOut();
		else if (act === 'unwatch') {
			watchNow();
			watchDeck?.pause();
			watching = null;
			watchState = 'idle';
			setParam('watch', null);
			paint();
		} else if (act === 'rewatch')
			openWatch(b.dataset.id!, Number(b.dataset.at) || 0, true);
		else if (act === 'forget') {
			recent = forgetWatched(b.dataset.id!);
			paint();
		}
	});

	on('pointerdown', (e) => {
		if (e.target === seek) dragging = true;
	});
	addEventListener('pointerup', () => (dragging = false), {
		signal: off.signal,
	});

	on('input', (e) => {
		const el = e.target as HTMLInputElement;
		const v = Number(el.value);
		if (el === seek) mixer?.seek(v);
		else if (el.matches('[data-jb-volume]')) {
			volume = v;
			keepVolume(v);
			ambient?.setVolume(v);
		} else if (el.matches('[data-jb-balance]')) {
			balance = v;
			keepBalance(v);
		} else if (el.matches('[data-jb-pixels]')) pixel = v;
		else if (el === link) linkError = '';
		paint();
	});

	on('change', (e) => {
		const el = e.target as HTMLInputElement & HTMLSelectElement;
		if (el.matches('[data-jb-genre-pick]'))
			pick({ genre: Number(el.value), track: 0 });
		else if (el.matches('[data-jb-mode]')) {
			mode = el.value as Mode;
			mixer?.setMode(mode);
			keepMode(mode);
		} else if (el.matches('[data-jb-fade]')) {
			fade = Number(el.value);
			mixer?.setFade(fade);
			keepFade(fade);
		} else if (el.matches('[data-jb-ambience]'))
			void setAmbient(el.value as AmbientMode);
		else if (el.matches('[data-jb-duck]')) {
			duck = el.checked;
			keepDuck(duck);
		}
		paint();
	});

	on('submit', (e) => {
		e.preventDefault();
		const v = parseVideo(link.value);
		if (!v) linkError = 'That is not a YouTube video link.';
		else {
			link.value = '';
			openWatch(v.id, v.at, true);
		}
		paint();
	});

	const ms = navigator.mediaSession;
	if (ms) {
		ms.setActionHandler('play', toggle);
		ms.setActionHandler('pause', toggle);
		ms.setActionHandler('nexttrack', () => skip(1));
		ms.setActionHandler('previoustrack', () => skip(-1));
	}

	timers.push(
		setInterval(() => {
			if (!watching) return;
			const before = watching.title;
			watchNow();
			if (watching?.title !== before) paint();
		}, 2000),
	);
	addEventListener('pagehide', watchNow, { signal: off.signal });

	const unstaff = $isStaff.subscribe((staff) => {
		if (!staff || genres !== base) return;
		loadReelGenre().then(
			(g) => {
				if (!g || genres !== base) return;
				genres = [...base, g];
				mixer?.setGenres(genres);
				const gi = genres.length - 1;
				const ol = document.createElement('ol');
				ol.className = 'rl-list';
				ol.dataset.jbList = String(gi);
				ol.hidden = true;
				ol.innerHTML = rowsFor(g, gi);
				field('[data-jb-lists]').append(ol);
				const named = find(genres, q.get('yt'));
				if (named && !mixer) place = named;
				paint();
			},
			() => {},
		);
	});

	field<HTMLInputElement>('[data-jb-volume]').value = String(volume);
	field<HTMLInputElement>('[data-jb-balance]').value = String(balance);
	field<HTMLInputElement>('[data-jb-duck]').checked = duck;
	field<HTMLSelectElement>('[data-jb-mode]').value = mode;
	field<HTMLSelectElement>('[data-jb-fade]').value = String(fade);

	const left = readNow();
	const carry =
		!popout && left && leftPlaying(left) && find(genres, left.id) ? left : null;
	place = start(genres, carry?.id ?? q.get('yt'));
	const w = parseVideo(q.get('watch') ?? '');
	if (w) openWatch(w.id, Number(q.get('wt')) || w.at, false);
	if ((popout || carry) && track()) {
		const m = warm();
		startPlaying(m, place, carry ? carry.at : Number(q.get('t')) || 0);
		const id = setTimeout(() => {
			stalled = m.snapshot().state !== 'playing';
			paint();
		}, START_MS);
		timers.push(id as unknown as ReturnType<typeof setInterval>);
	}
	paint();

	return () => {
		off.abort();
		unstaff();
		timers.forEach((t) => clearInterval(t));
		share?.close();
		mixer?.destroy();
		watchDeck?.destroy();
		ambient?.stop();
	};
}
