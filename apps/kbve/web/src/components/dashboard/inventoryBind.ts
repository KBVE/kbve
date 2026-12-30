import { $auth } from '@kbve/droid/state/auth';
import { InventoryItemSchema } from '@kbve/proto/wallet-schema';
import { initSupa } from '@/lib/supa';
import { get, sessionToken } from './sessionFetch';
import { itemHtml, kindLabel, kinds, stats, visible, type Item, type Pick } from './inventoryView';
import { esc } from './html';
import { finder, setText } from './binder';

type View = 'loading' | 'unauthenticated' | 'ready';

export const INVENTORY_CACHE = 'cache:inventory:me';
const LIMIT = 200;

interface Snap {
	user_id: string;
	items: Item[];
}

export interface InventoryDeps {
	token: () => Promise<string | null>;
	get: <T>(path: string, token: string) => Promise<T>;
}

const liveDeps: InventoryDeps = { token: sessionToken, get };

export function bindInventory(
	root: HTMLElement,
	deps: InventoryDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);
	const icons: Record<string, string> = {};
	for (const t of root.querySelectorAll<HTMLTemplateElement>('template[data-iv-icon]'))
		icons[t.dataset['ivIcon']!] = t.innerHTML.trim();

	let uid: string | null = null;
	let snap: Snap | null = null;
	let err: string | null = null;
	const pick: Pick = { kind: 'all', query: '' };
	let disposed = false;

	const setView = (v: View) => {
		if (v === 'unauthenticated') document.documentElement.removeAttribute('data-session-hint');
		root.dataset['orView'] = v;
	};

	const paintFilters = (items: readonly Item[]) => {
		const box = $<HTMLElement>('[data-iv-filters]');
		if (!box) return;
		const s = stats(items);
		const chips: [string, string, number][] = [
			['all', 'All', items.length],
			...kinds(items).map(([k, n]) => [k, kindLabel(k), n] as [string, string, number]),
			...(s.listed ? [['listed', 'Listed', s.listed] as [string, string, number]] : []),
		];
		if (!chips.some(([k]) => k === pick.kind)) pick.kind = 'all';
		const html = chips
			.map(
				([k, label, n]) =>
					`<button type="button" class="bd-seg__btn" data-iv-filter="${esc(k)}" aria-pressed="${k === pick.kind}">${esc(label)}<span class="bd-seg__n">${n}</span></button>`,
			)
			.join('');
		if (box.innerHTML !== html) box.innerHTML = html;
		box.hidden = chips.length < 3;
		const cell = $<HTMLElement>('[data-iv-filters-cell]');
		if (cell) cell.hidden = box.hidden;
	};

	const paint = () => {
		const failed = $<HTMLElement>('[data-iv-error]');
		if (failed) {
			failed.hidden = !err;
			setText(
				$('[data-iv-error-text]'),
				!err ? '' : snap ? 'Showing your last saved copy; the latest could not load.' : `Inventory unavailable (${err}).`,
			);
		}
		if (!snap) return;
		const items = snap.items;
		const s = stats(items);
		setText($('[data-iv-stat="items"]'), s.items.toLocaleString());
		setText($('[data-iv-stat="kinds"]'), s.kinds.toLocaleString());
		setText(
			$('[data-iv-stat-note="kinds"]'),
			kinds(items).map(([k]) => kindLabel(k)).join(', ') || 'None yet',
		);
		setText($('[data-iv-stat="listed"]'), s.listed.toLocaleString());
		setText($('[data-iv-stat="units"]'), s.units.toLocaleString());
		const mix = $<HTMLElement>('[data-iv-mix]');
		if (mix) {
			const k = kinds(items);
			const html = k.length
				? `<div class="iv-bar" role="img" aria-label="${esc(k.map(([n, c]) => `${c} ${kindLabel(n)}`).join(', '))}">${k
						.map(([n, c], i) => `<span class="iv-bar__seg" data-i="${i % 4}" style="flex-grow:${c}"></span>`)
						.join('')}</div><ul class="iv-key">${k
						.map(([n, c], i) => `<li data-i="${i % 4}"><span>${esc(kindLabel(n))}</span><span class="iv-key__n">${c}</span></li>`)
						.join('')}</ul>`
				: '<p class="iv-mix__none">Nothing owned yet.</p>';
			if (mix.innerHTML !== html) mix.innerHTML = html;
		}
		paintFilters(items);
		const shown = visible(items, pick);
		const grid = $<HTMLElement>('[data-iv-grid]');
		if (grid) {
			grid.removeAttribute('data-sk');
			const html = shown.map((i) => itemHtml(i, icons)).join('');
			if (grid.innerHTML !== html) grid.innerHTML = html;
		}
		const empty = $<HTMLElement>('[data-iv-empty]');
		if (empty) {
			empty.hidden = shown.length > 0;
			setText(
				$('[data-iv-empty-text]'),
				items.length
					? 'Nothing here matches. Clear the search or pick another kind.'
					: 'Nothing owned yet. A store drop lands here the moment it mints.',
			);
		}
		const search = $<HTMLElement>('[data-iv-search-box]');
		if (search) search.hidden = items.length < 6;
	};

	const load = async (id: string) => {
		const token = await deps.token();
		if (disposed || uid !== id) return;
		if (!token) {
			err = 'no session';
			return paint();
		}
		try {
			const items = InventoryItemSchema.array().parse(
				await deps.get<unknown>(`/api/v1/inventory/me/items?limit=${LIMIT}`, token),
			);
			if (disposed || uid !== id) return;
			snap = { user_id: id, items };
			err = null;
			try {
				localStorage.setItem(INVENTORY_CACHE, JSON.stringify(snap));
			} catch {
				/* quota */
			}
		} catch (e) {
			err = e instanceof Error ? e.message : 'failed';
		}
		paint();
	};

	const seed = (id: string) => {
		try {
			const c = JSON.parse(localStorage.getItem(INVENTORY_CACHE) || 'null') as Snap | null;
			if (c?.user_id === id && Array.isArray(c.items)) snap = c;
		} catch {
			/* unreadable */
		}
	};

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			snap = null;
			setView('unauthenticated');
			return;
		}
		setView('ready');
		if (uid === id) return;
		uid = id;
		seed(id);
		paint();
		void load(id);
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const chip = t.closest<HTMLElement>('[data-iv-filter]');
		if (chip) {
			pick.kind = chip.dataset['ivFilter'] ?? 'all';
			return paint();
		}
		const retry = t.closest<HTMLButtonElement>('[data-iv-retry]');
		if (retry && uid) {
			retry.disabled = true;
			retry.textContent = 'Trying…';
			void load(uid).finally(() => {
				retry.disabled = false;
				retry.textContent = 'Try again';
			});
		}
	};
	const onInput = (e: Event) => {
		const input = (e.target as Element).closest<HTMLInputElement>('[data-iv-search]');
		if (!input) return;
		pick.query = input.value;
		paint();
	};
	root.addEventListener('click', onClick);
	root.addEventListener('input', onInput);

	const early = $auth.get();
	if (early.tone === 'auth' && early.id) {
		seed(early.id);
		paint();
	}

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		root.removeEventListener('input', onInput);
		off?.();
	};
}
