import { $isStaff } from '@kbve/droid';
import { initSupa } from '@/lib/supa';
import {
	finder,
	listen,
	scheduler,
	setRows,
	setText,
} from '../dashboard/binder';
import { libraryRows } from './reelLibrary';
import {
	$reelHealth,
	$reelList,
	$reelListError,
	$reelListLoading,
	$reelLive,
	$reelSelectedId,
	deleteTorrent,
	refreshReelList,
	selectReel,
} from './reelService';

/** While anything downloads, the library is asked this often. */
const ACTIVE_MS = 4000;

/** The library: what reel holds, its progress and cost, play and delete. */
export function bindReelConsole(root: HTMLElement): () => void {
	const $ = finder(root);
	const list = $<HTMLElement>('[data-lib-list]')!;
	let busy: string | null = null;
	let actionError: string | null = null;
	let timer: ReturnType<typeof setInterval> | null = null;

	const paint = scheduler(() => {
		const staff = $isStaff.get();
		const items = $reelList.get();
		const listError = $reelListError.get();
		const loading = $reelListLoading.get();
		const waiting = !$reelHealth.get() && !listError;

		const refresh = $<HTMLButtonElement>('[data-lib-refresh]')!;
		refresh.disabled = !staff;
		refresh.setAttribute('aria-busy', String(loading));
		const error = actionError ?? listError;
		const err = $<HTMLElement>('[data-lib-error]')!;
		err.hidden = !error;
		setText(err, error ?? '');
		$<HTMLElement>('[data-lib-wait]')!.hidden = !waiting;
		$<HTMLElement>('[data-lib-empty]')!.hidden = waiting || items.length > 0;
		list.setAttribute('aria-busy', String(loading));
		setRows(
			list,
			libraryRows(items, $reelLive.get(), $reelSelectedId.get(), busy),
		);

		const active = staff && items.some((t) => t.state === 'Leeching');
		if (active && !timer)
			timer = setInterval(() => void refreshReelList(), ACTIVE_MS);
		if (!active && timer) {
			clearInterval(timer);
			timer = null;
		}
	});

	async function remove(id: string) {
		const t = $reelList.get().find((x) => x.id === id);
		if (!t || !confirm(`Delete "${t.name || t.id}"? This purges its cache.`))
			return;
		busy = id;
		actionError = null;
		paint();
		try {
			await deleteTorrent(id);
			await refreshReelList();
		} catch (e) {
			actionError = e instanceof Error ? e.message : 'delete failed';
		} finally {
			busy = null;
			paint();
		}
	}

	const off = new AbortController();
	root.addEventListener(
		'click',
		(e) => {
			const el = e.target as Element;
			if (el.closest('[data-lib-refresh]')) return void refreshReelList();
			const play = el.closest<HTMLElement>('[data-play]');
			if (play) return selectReel(play.dataset.play!);
			const del = el.closest<HTMLElement>('[data-delete]');
			if (del) void remove(del.dataset.delete!);
		},
		{ signal: off.signal },
	);

	const unstaff = $isStaff.subscribe(
		(staff) => staff && void refreshReelList(),
	);
	const unlisten = listen(
		[
			$isStaff,
			$reelList,
			$reelListError,
			$reelListLoading,
			$reelLive,
			$reelHealth,
			$reelSelectedId,
		],
		paint,
	);
	void initSupa().catch(() => {});
	paint();
	return () => {
		off.abort();
		unstaff();
		unlisten();
		if (timer) clearInterval(timer);
	};
}
