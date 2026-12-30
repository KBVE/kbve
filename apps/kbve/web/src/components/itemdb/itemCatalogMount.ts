import { compare, matches, readFilters, writeFilters, type Filters, type SortId, type TileData } from './itemCatalog';

const tileOf = (li: HTMLElement): TileData => ({
	name: li.dataset['name'] ?? '',
	rarity: li.dataset['rarity'] ?? '',
	types: li.dataset['types'] ?? '',
	games: li.dataset['games'] ?? '',
	price: Number(li.dataset['price']) || 0,
});

/** Filters and sorts the catalog's own server-rendered tiles; nothing is
 *  fetched, and without this the full list stands as built. */
export function mountCatalog(root: HTMLElement): () => void {
	const $ = <T extends Element>(s: string) => root.querySelector<T>(s);
	const form = $<HTMLFormElement>('[data-cat-controls]');
	const q = $<HTMLInputElement>('[data-cat-q]');
	const rarity = $<HTMLSelectElement>('[data-cat-rarity]');
	const type = $<HTMLSelectElement>('[data-cat-type]');
	const game = $<HTMLSelectElement>('[data-cat-game]');
	const sort = $<HTMLSelectElement>('[data-cat-sort]');
	const items = [...root.querySelectorAll<HTMLElement>('.cat__item')].map((li) => ({ li, t: tileOf(li) }));
	let filters: Filters = readFilters(location.search);

	const paintControls = () => {
		if (q && document.activeElement !== q) q.value = filters.q;
		if (rarity) rarity.value = filters.rarity;
		if (type) type.value = filters.type;
		if (game) game.value = filters.game;
		if (sort) sort.value = filters.sort;
	};

	const apply = () => {
		let shown = 0;
		const by = compare(filters.sort as SortId);
		root.querySelectorAll<HTMLElement>('[data-cat-tier]').forEach((tier) => {
			const grid = tier.querySelector('.cat__grid');
			const mine = items.filter((x) => x.li.parentElement === grid);
			let n = 0;
			for (const x of mine) {
				const ok = matches(x.t, filters);
				x.li.hidden = !ok;
				if (ok) n++;
				// An item of several types reads as the one being filtered for.
				const label = x.li.querySelector('.cat__type');
				const shown = filters.type && x.t.types.split(' ').includes(filters.type) ? filters.type : (x.li.dataset['primary'] ?? '');
				if (label && label.textContent !== shown) label.textContent = shown;
			}
			// Reordering moves only the nodes already there, so nothing is
			// rebuilt and focus inside a tile survives a re-sort.
			const order = [...mine].sort((a, b) => by(a.t, b.t));
			if (grid && order.some((x, i) => grid.children[i] !== x.li)) for (const x of order) grid.appendChild(x.li);
			tier.hidden = n === 0;
			const count = tier.querySelector('[data-cat-tier-n]');
			if (count) count.textContent = String(n);
			shown += n;
		});
		const count = $('[data-cat-count]');
		if (count) count.textContent = String(shown);
		const none = $<HTMLElement>('[data-cat-none]');
		if (none) none.hidden = shown > 0;
	};

	const commit = (next: Partial<Filters>) => {
		filters = { ...filters, ...next };
		history.replaceState(history.state, '', `${location.pathname}${writeFilters(filters)}${location.hash}`);
		apply();
	};

	let timer: number | undefined;
	const onInput = () => {
		window.clearTimeout(timer);
		timer = window.setTimeout(() => commit({ q: (q?.value ?? '').trim().slice(0, 80) }), 120);
	};
	const onChange = (e: Event) => {
		const el = e.target as HTMLElement;
		if (el === rarity) commit({ rarity: rarity.value });
		else if (el === type) commit({ type: type.value });
		else if (el === game) commit({ game: game.value });
		else if (el === sort) commit({ sort: sort.value as SortId });
	};
	const onReset = (e: Event) => {
		if (!(e.target as Element).closest('[data-cat-reset]')) return;
		e.preventDefault();
		filters = { q: '', rarity: '', type: '', game: '', sort: 'name' };
		paintControls();
		commit({});
		q?.focus();
	};
	const onSubmit = (e: SubmitEvent) => e.preventDefault();

	q?.addEventListener('input', onInput);
	root.addEventListener('change', onChange);
	root.addEventListener('click', onReset);
	form?.addEventListener('submit', onSubmit);

	if (form) form.hidden = false;
	paintControls();
	apply();

	return () => {
		window.clearTimeout(timer);
		q?.removeEventListener('input', onInput);
		root.removeEventListener('change', onChange);
		root.removeEventListener('click', onReset);
		form?.removeEventListener('submit', onSubmit);
	};
}
