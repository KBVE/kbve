import { Mixer, START_MS } from './mixer';
import {
	FRESH_MS,
	KEEP_MS,
	leftPlaying,
	liveElsewhere,
	readNow,
	Share,
	type Cmd,
	type Now,
} from './now';
import { Order } from './order';
import { find, trackAt, type Genre } from './queue';
import { storedFade, storedMode, storedVolume } from './settings';
import { YouTubeDeck } from './youtube';
import './mini.css';

let tracks: Promise<Genre[]> | null = null;
const loadTracks = () =>
	(tracks ??= fetch('/media/music/tracks.json').then((r) => {
		if (!r.ok) throw new Error(`tracks ${r.status}`);
		return r.json() as Promise<Genre[]>;
	}));

interface Remote {
	from: string;
	now: Now;
	popout: boolean;
	seen: number;
}

/** The strip on every other page: carries on what the jukebox played, or works one playing elsewhere. */
export function mount(first: Now) {
	const root = document.createElement('aside');
	root.className = 'jb-mini';
	root.setAttribute('aria-label', 'Music');
	root.innerHTML = `
		<div class="jb-mini__stage" hidden>
			<div class="jb-mini__deck"><div></div></div>
			<div class="jb-mini__deck"><div></div></div>
		</div>
		<div class="jb-mini__bar">
			<a class="jb-mini__now" href="/media/music/">
				<span class="jb-mini__genre"></span>
				<span class="jb-mini__title"></span>
			</a>
			<button type="button" class="jb-mini__btn jb-mini__play" data-act="toggle"></button>
			<button type="button" class="jb-mini__btn" data-act="next" aria-label="Next track">Next</button>
			<button type="button" class="jb-mini__btn" data-act="close" aria-label="Close the player">&times;</button>
		</div>`;
	const $ = <T extends Element>(s: string) => root.querySelector(s) as T;
	const stage = $<HTMLElement>('.jb-mini__stage');
	const decks = [...stage.children] as HTMLElement[];
	const link = $<HTMLAnchorElement>('.jb-mini__now');
	const genreText = $<HTMLElement>('.jb-mini__genre');
	const titleText = $<HTMLElement>('.jb-mini__title');
	const play = $<HTMLButtonElement>('[data-act=toggle]');
	const next = $<HTMLButtonElement>('[data-act=next]');

	let held: Now = first;
	let remote: Remote | null = liveElsewhere(first)
		? { from: '', now: first, popout: false, seen: Date.now() }
		: null;
	let mixer: Mixer | null = null;
	let genres: Genre[] = [];
	let stalled = false;
	let ticker: ReturnType<typeof setInterval> | null = null;
	let shownId = '';

	const share = new Share({
		onTook: () => mixer?.pause(),
		onCmd: (c) => local(c),
		onLive: (m) => {
			remote = { from: m.from, now: m.now, popout: m.popout, seen: Date.now() };
			draw();
		},
	});

	function local(c: Cmd) {
		if (!mixer) return;
		if (c === 'next') mixer.next();
		else if (c === 'prev') mixer.prev();
		else if (stalled) {
			mixer.resume();
			stalled = false;
		} else mixer.toggle();
	}

	function draw() {
		const snap = mixer?.snapshot();
		const t = snap && trackAt(genres, snap.place);
		const mine = !!t && !(remote?.now.playing && snap?.state !== 'playing');
		let n: Now;
		let playing: boolean;
		if (mine && snap && t) {
			playing = snap.state === 'playing';
			if (playing) stalled = false;
			n = {
				id: t.id,
				title: t.title,
				genre: genres[snap.place.genre]?.title ?? '',
				at: Math.floor(snap.time),
				playing,
				when: Date.now(),
			};
			share.report(n);
			if (n.id !== shownId) media(n);
		} else if (remote) {
			n = remote.now;
			playing = n.playing;
		} else {
			n = held;
			playing = false;
		}
		shownId = n.id;
		root.dataset.mode = mine ? 'here' : remote ? 'away' : 'held';
		stage.hidden = !mine;
		genreText.textContent = mine
			? n.genre
			: remote
				? `${remote.popout ? 'In the pop-out' : 'In another tab'} · ${n.genre}`
				: n.genre;
		titleText.textContent = n.title;
		link.href = `/media/music/?yt=${n.id}`;
		play.textContent = playing
			? 'Pause'
			: mine && stalled
				? 'Resume'
				: mine || remote
					? 'Play'
					: 'Resume';
		play.setAttribute('aria-pressed', String(playing));
		play.disabled = !mine && !!remote && !remote.from;
		next.hidden = !mine && !remote;
		next.disabled = play.disabled;
	}

	function media(n: Now) {
		const ms = navigator.mediaSession;
		if (!ms) return;
		ms.metadata = new MediaMetadata({
			title: n.title,
			artist: n.genre,
			album: 'KBVE Jukebox',
		});
		ms.setActionHandler('play', () => local('toggle'));
		ms.setActionHandler('pause', () => local('toggle'));
		ms.setActionHandler('nexttrack', () => local('next'));
		ms.setActionHandler('previoustrack', () => local('prev'));
	}

	/** A track only the jukebox page can find, such as one of reel's, is played there. */
	async function begin(n: Now, click: boolean) {
		try {
			genres = await loadTracks();
		} catch {
			return;
		}
		if (mixer) return;
		const at = find(genres, n.id);
		if (!at) {
			if (click) location.href = `/media/music/?yt=${encodeURIComponent(n.id)}`;
			return;
		}
		const v = storedVolume();
		stage.hidden = false;
		const m = new Mixer(
			genres,
			[
				new YouTubeDeck(decks[0].firstElementChild as HTMLElement, v),
				new YouTubeDeck(decks[1].firstElementChild as HTMLElement, v),
			],
			new Order(genres, storedMode()),
			{
				volume: v,
				fade: storedFade(),
				onChange: (s) => {
					decks.forEach((d, i) =>
						d.toggleAttribute('data-front', i === s.front),
					);
					draw();
				},
			},
		);
		mixer = m;
		remote = null;
		m.begin(at, n.at);
		ticker = setInterval(() => m.tick(), 250);
		setTimeout(() => {
			stalled = m.snapshot().state !== 'playing';
			draw();
		}, START_MS);
		draw();
	}

	function close() {
		if (ticker) clearInterval(ticker);
		clearInterval(watch);
		mixer?.destroy();
		share.close(!remote);
		root.remove();
	}

	root.addEventListener(
		'pointerenter',
		() => void loadTracks().catch(() => {}),
		{
			once: true,
		},
	);
	root.addEventListener('click', (e) => {
		const act = (e.target as Element).closest('button')?.dataset.act;
		if (act === 'close') return close();
		if (act !== 'toggle' && act !== 'next') return;
		if (mixer && !remote?.now.playing) return local(act);
		if (remote?.from) return share.send(remote.from, act);
		if (!mixer) void begin(held, true);
	});

	const watch = setInterval(() => {
		if (!remote || Date.now() - remote.seen < FRESH_MS) return;
		remote = null;
		const n = readNow();
		if (!mixer && n?.id.includes('/')) {
			clearInterval(watch);
			share.close();
			root.remove();
			return;
		}
		if (!mixer && (!n || Date.now() - n.when > KEEP_MS)) return close();
		if (n) held = n;
		draw();
	}, 1000);

	document.body.append(root);
	draw();
	if (!remote && leftPlaying(first)) void begin(first, false);
}
