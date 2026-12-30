import { $auth } from '@kbve/droid/state/auth';
import { StoreOrderSchema, StorePurchaseSchema } from '@kbve/proto/wallet-schema';
import { initSupa } from '@/lib/supa';
import { get, sessionToken } from './sessionFetch';
import {
	entries,
	entryHtml,
	summary,
	timelineHtml,
	type Filter,
	type Icons,
	type Order,
	type Purchase,
} from './ordersView';
import { finder, setText } from './binder';

type View = 'loading' | 'unauthenticated' | 'ready';

export const ORDERS_CACHE = 'cache:orders:me';
const LIMIT = 100;

interface Snap {
	user_id: string;
	purchases: Purchase[];
	orders: Order[];
}

export interface OrdersDeps {
	token: () => Promise<string | null>;
	get: <T>(path: string, token: string) => Promise<T>;
}

const liveDeps: OrdersDeps = { token: sessionToken, get };

export function bindOrders(
	root: HTMLElement,
	deps: OrdersDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);
	const icons: Icons = {};
	for (const t of root.querySelectorAll<HTMLTemplateElement>('template[data-or-icon]'))
		icons[t.dataset['orIcon'] as keyof Icons] = t.innerHTML.trim();

	let uid: string | null = null;
	let snap: Snap | null = null;
	let err: string | null = null;
	let filter: Filter = 'all';
	let disposed = false;

	const setView = (v: View) => {
		if (v === 'unauthenticated') document.documentElement.removeAttribute('data-session-hint');
		root.dataset['orView'] = v;
	};

	const paint = () => {
		const list = $<HTMLElement>('[data-or-list]');
		const empty = $<HTMLElement>('[data-or-empty]');
		const failed = $<HTMLElement>('[data-or-error]');
		if (!snap) {
			if (failed) {
				failed.hidden = !err;
				setText($('[data-or-error-text]'), err ? `Orders unavailable (${err}).` : '');
			}
			return;
		}
		const s = summary(snap.purchases, snap.orders);
		setText($('[data-or-stat="spent"]'), s.spent.toLocaleString());
		setText($('[data-or-stat="receipts"]'), s.receipts.toLocaleString());
		setText($('[data-or-stat="shipments"]'), s.shipments.toLocaleString());
		setText($('[data-or-stat="moving"]'), s.moving.toLocaleString());
		setText(
			$('[data-or-stat-note="moving"]'),
			s.moving ? 'Paid, being made or shipped' : s.shipments ? 'All settled' : 'Nothing shipped yet',
		);
		for (const el of root.querySelectorAll<HTMLElement>('[data-or-count]')) {
			const k = el.dataset['orCount'] as Filter;
			el.textContent = String(k === 'all' ? s.receipts + s.shipments : k === 'digital' ? s.receipts : s.shipments);
		}
		const all = entries(snap.purchases, snap.orders);
		const latest = $<HTMLElement>('[data-or-latest]');
		if (latest) {
			const html = all[0]
				? `<ul class="or-rows">${entryHtml(all[0], icons)}</ul>`
				: '<p class="or-latest__none">Nothing yet. Your first purchase shows up here.</p>';
			if (latest.innerHTML !== html) latest.innerHTML = html;
		}
		const html = timelineHtml(all, filter, icons);
		if (list) {
			list.removeAttribute('data-sk');
			if (list.innerHTML !== html) list.innerHTML = html;
		}
		if (empty) {
			empty.hidden = !!html;
			setText(
				$('[data-or-empty-text]'),
				all.length
					? filter === 'digital'
						? 'No digital items yet.'
						: 'Nothing shipped yet.'
					: 'No purchases yet. What you buy in the store lands here as a receipt.',
			);
		}
		if (failed) {
			failed.hidden = !err;
			setText($('[data-or-error-text]'), err ? 'Showing your last saved copy; the latest could not load.' : '');
		}
	};

	const load = async (id: string) => {
		const token = await deps.token();
		if (disposed || uid !== id) return;
		if (!token) {
			err = 'no session';
			return paint();
		}
		try {
			const [purchases, orders] = await Promise.all([
				deps
					.get<unknown>(`/api/v1/store/me/purchases?limit=${LIMIT}`, token)
					.then((r) => StorePurchaseSchema.array().parse(r)),
				deps
					.get<unknown>(`/api/v1/store/me/orders?limit=${LIMIT}`, token)
					.then((r) => StoreOrderSchema.array().parse(r)),
			]);
			if (disposed || uid !== id) return;
			snap = { user_id: id, purchases, orders };
			err = null;
			try {
				localStorage.setItem(ORDERS_CACHE, JSON.stringify(snap));
			} catch {
				/* quota */
			}
		} catch (e) {
			err = e instanceof Error ? e.message : 'failed';
		}
		paint();
	};

	// The last answer paints first, so a return visit shows receipts before
	// the wallet service has answered.
	const seed = (id: string) => {
		try {
			const c = JSON.parse(localStorage.getItem(ORDERS_CACHE) || 'null') as Snap | null;
			if (c?.user_id === id && Array.isArray(c.purchases) && Array.isArray(c.orders)) snap = c;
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

	const select = (next: Filter) => {
		filter = next;
		for (const b of root.querySelectorAll<HTMLButtonElement>('[data-or-filter]')) {
			const on = b.dataset['orFilter'] === next;
			b.setAttribute('aria-pressed', String(on));
		}
		paint();
	};

	const onClick = (e: MouseEvent) => {
		const b = (e.target as Element).closest<HTMLElement>('[data-or-filter]');
		if (b) return select(b.dataset['orFilter'] as Filter);
		const retry = (e.target as Element).closest<HTMLButtonElement>('[data-or-retry]');
		if (retry && uid) {
			retry.disabled = true;
			retry.textContent = 'Trying…';
			void load(uid).finally(() => {
				retry.disabled = false;
				retry.textContent = 'Try again';
			});
		}
	};
	root.addEventListener('click', onClick);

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
		off?.();
	};
}
