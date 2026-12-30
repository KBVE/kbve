import {
	finder,
	listen,
	scheduler,
	setRows,
	setText,
} from '../dashboard/binder';
import {
	$reelList,
	addTorrent,
	formatBytes,
	refreshReelList,
} from './reelService';
import {
	foundRows,
	searchReels,
	unreachable,
	type ReelKind,
	type ReelSearchDocument,
	type ReelSort,
} from './reelSearch';

const message = (e: unknown, fallback: string) =>
	e instanceof Error ? e.message : fallback;

/** Find: the search over reel's sources, and a fetch by magnet or .torrent link. */
export function bindReelFind(root: HTMLElement): () => void {
	const $ = finder(root);
	const search = $<HTMLFormElement>('[data-rl-search]')!;
	const fetchForm = $<HTMLFormElement>('[data-rl-fetch]')!;
	const source = fetchForm.elements.namedItem('source') as HTMLInputElement;
	const results = $<HTMLElement>('[data-rl-results]')!;
	const sort = $<HTMLSelectElement>('[data-rl-sort]')!;

	let doc: ReelSearchDocument | null = null;
	let busy = false;
	let error = '';
	let turn = 0;
	const adding = new Set<string>();
	let fetching = false;
	let fetchError = '';

	const paint = scheduler(() => {
		const down = doc ? unreachable(doc) : [];
		const err = $<HTMLElement>('[data-rl-search-error]')!;
		err.hidden = !error;
		setText(err, error);
		const warn = $<HTMLElement>('[data-rl-down]')!;
		warn.hidden = !down.length;
		setText(warn, down.length ? `No answer from ${down.join(', ')}.` : '');
		const note = $<HTMLElement>('[data-rl-search-note]')!;
		const said =
			busy && !doc
				? 'Searching…'
				: !busy && !doc && !error
					? 'An empty search lists what is popular in each source.'
					: doc && !doc.results.length && !down.length
						? 'Nothing found.'
						: '';
		note.hidden = !said;
		setText(note, said);
		$('[data-rl-found]')?.setAttribute('aria-busy', String(busy));
		(search.querySelector('button') as HTMLButtonElement).disabled = busy;
		results.hidden = !doc;
		if (doc) {
			const held = new Set(
				$reelList
					.get()
					.filter((t) => t.state === 'Leeching' || t.state === 'Seeding')
					.map((t) => t.id),
			);
			setRows(
				results,
				foundRows(doc, held, adding, formatBytes, sort.value as ReelSort),
			);
		}

		const go = fetchForm.querySelector('button') as HTMLButtonElement;
		go.disabled = fetching || !source.value.trim();
		setText(go, fetching ? 'Adding…' : 'Fetch');
		source.disabled = fetching;
		const ferr = $<HTMLElement>('[data-rl-fetch-error]')!;
		ferr.hidden = !fetchError;
		setText(ferr, fetchError);
	});

	const off = new AbortController();
	const signal = off.signal;

	search.addEventListener(
		'submit',
		async (e) => {
			e.preventDefault();
			const mine = ++turn;
			const data = new FormData(search);
			busy = true;
			error = '';
			paint();
			try {
				const found = await searchReels(
					String(data.get('q') ?? '').trim(),
					String(data.get('kind') ?? '') as ReelKind | '',
				);
				if (mine === turn) doc = found;
			} catch (err) {
				if (mine === turn) error = message(err, 'search failed');
			} finally {
				if (mine === turn) busy = false;
				paint();
			}
		},
		{ signal },
	);

	results.addEventListener(
		'click',
		async (e) => {
			const b = (e.target as Element).closest<HTMLButtonElement>('[data-add]');
			const f = b && doc?.results.find((r) => r.info_hash === b.dataset.add);
			if (!f) return;
			adding.add(f.info_hash);
			error = '';
			paint();
			try {
				await addTorrent(f.add);
				await refreshReelList();
			} catch (err) {
				error = message(err, 'could not be added');
			} finally {
				adding.delete(f.info_hash);
				paint();
			}
		},
		{ signal },
	);

	source.addEventListener('input', paint, { signal });
	sort.addEventListener('change', paint, { signal });
	fetchForm.addEventListener(
		'submit',
		async (e) => {
			e.preventDefault();
			const src = source.value.trim();
			if (!src) return;
			fetching = true;
			fetchError = '';
			paint();
			try {
				await addTorrent(src);
				source.value = '';
				await refreshReelList();
			} catch (err) {
				fetchError = message(err, 'add failed');
			} finally {
				fetching = false;
				paint();
			}
		},
		{ signal },
	);

	const unlisten = listen([$reelList], paint);
	paint();
	return () => {
		off.abort();
		unlisten();
	};
}
