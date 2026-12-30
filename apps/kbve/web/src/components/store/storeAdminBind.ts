import { $auth } from '@kbve/droid/state/auth';
import {
	StoreProductDetailSchema,
	StoreProductSchema,
	StoreStaffOrderSchema,
	type StoreAdvanceOrderRequest,
	type Tracking,
} from '@kbve/proto/wallet-schema';
import { initSupa } from '@/lib/supa';
import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import { setHtml, setRows, finder, setText } from '../dashboard/binder';
import { sessionToken } from '../dashboard/sessionFetch';
import {
	errorText,
	nextUpHtml,
	nextUp,
	orderRowHtml,
	productRowHtml,
	queue,
	summary,
	type CatalogStatus,
	type OrderStatus,
	type Parked,
	type QueueFilter,
	type RowCtx,
	type StaffOrder,
	type StoreProduct,
	type StoreProductDetail,
	type VariantState,
} from './storeAdminView';
import { EDIT_EVENT, SAVED_EVENT, type EditTarget, type Saved } from './storeAdminForm';

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';

export const STORE_ADMIN_CACHE = 'cache:store:staff';
export const ORDER_LIMIT = 200;
const TIMEOUT_MS = 15_000;

export class HttpError extends Error {
	constructor(
		public status: number,
		message: string,
	) {
		super(message);
	}
}

interface Snap {
	user_id: string;
	orders: StaffOrder[];
	products: StoreProduct[];
	parked: Parked;
}

export interface StoreAdminDeps {
	token: () => Promise<string | null>;
	call: <T>(method: 'GET' | 'POST', path: string, token: string, body?: unknown) => Promise<T>;
}

async function call<T>(method: 'GET' | 'POST', path: string, token: string, body?: unknown): Promise<T> {
	const res = await fetch(`${DASH_PROXY_BASE}${path}`, {
		method,
		headers: {
			Authorization: `Bearer ${token}`,
			...(body === undefined ? {} : { 'Content-Type': 'application/json' }),
		},
		body: body === undefined ? undefined : JSON.stringify(body),
		signal: AbortSignal.timeout(TIMEOUT_MS),
	});
	const raw = await res.text();
	let json: unknown;
	try {
		json = raw ? JSON.parse(raw) : undefined;
	} catch {
		json = undefined;
	}
	if (!res.ok) {
		const j = (json ?? {}) as { error?: string; message?: string };
		throw new HttpError(res.status, j.message ?? j.error ?? '');
	}
	return json as T;
}

const liveDeps: StoreAdminDeps = { token: sessionToken, call };

const emptyParked = (): Parked => ({ products: {}, variants: {} });

export function bindStoreAdmin(
	root: HTMLElement,
	deps: StoreAdminDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);

	let uid: string | null = null;
	let snap: Snap | null = null;
	let filter: QueueFilter = 'todo';
	const errs: Record<'queue' | 'products', string | null> = { queue: null, products: null };
	const ctx: RowCtx = { armed: null, busy: null, shipping: null };
	const open = new Set<string>();
	const variants = new Map<string, VariantState>();
	let disposed = false;

	const setView = (v: View) => {
		if (v === 'unauthenticated' || v === 'forbidden') document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['saView'] = v;
	};

	const titles = () => {
		const m = new Map<string, string>();
		for (const p of Object.values(snap?.parked.products ?? {})) m.set(p.product.product_id, p.product.title);
		for (const p of snap?.products ?? []) m.set(p.product_id, p.title);
		return m;
	};

	const paintErrors = () => {
		for (const k of ['queue', 'products'] as const) {
			const box = $<HTMLElement>(`[data-sa-error="${k}"]`);
			if (!box) continue;
			box.hidden = !errs[k];
			setText(box.querySelector('[data-sa-error-text]'), errs[k] ?? '');
		}
	};

	const paint = () => {
		paintErrors();
		if (!snap) return;
		const t = titles();
		const s = summary(snap.orders, snap.products, Date.now());
		setText($('[data-sa-stat="live"]'), s.live.toLocaleString());
		setText($('[data-sa-stat-note="live"]'), s.live ? `${s.physical.toLocaleString()} ship physically` : 'Nothing on sale');
		setText($('[data-sa-stat="todo"]'), s.todo.toLocaleString());
		setText(
			$('[data-sa-stat-note="todo"]'),
			s.oldest ? `Oldest paid ${new Date(s.oldest).toLocaleDateString(undefined, { month: 'short', day: 'numeric' })}` : 'Queue is clear',
		);
		setText($('[data-sa-stat="shipped"]'), s.shippedWeek.toLocaleString());
		setText($('[data-sa-stat-note="shipped"]'), `${s.deliveredWeek.toLocaleString()} already delivered`);
		setText($('[data-sa-stat="refunds"]'), s.refunds.toLocaleString());
		setText(
			$('[data-sa-stat-note="refunds"]'),
			snap.orders.length >= ORDER_LIMIT ? `In the latest ${ORDER_LIMIT} orders` : 'All time',
		);
		const aside = $('[data-sa-next]');
		if (aside) setHtml(aside, nextUpHtml(nextUp(snap.orders, t)));

		setText($('[data-sa-count="todo"]'), String(s.todo));
		setText($('[data-sa-count="shipped"]'), String(queue(snap.orders, 'shipped').length));
		setText($('[data-sa-count="all"]'), String(snap.orders.length));

		const rows = queue(snap.orders, filter);
		const list = $<HTMLElement>('[data-sa-orders]');
		if (list) {
			list.removeAttribute('data-sk');
			setRows(list, rows.map((o) => orderRowHtml(o, t, ctx)).join(''));
			list.hidden = !rows.length;
		}
		const empty = $<HTMLElement>('[data-sa-orders-empty]');
		if (empty) {
			empty.hidden = rows.length > 0;
			setText(
				empty.querySelector('[data-sa-empty-text]'),
				filter === 'todo'
					? 'Nothing to fulfil. Paid physical orders wait here until they ship.'
					: filter === 'shipped'
						? 'Nothing on the way right now.'
						: 'No physical orders yet.',
			);
		}

		const products = $<HTMLElement>('[data-sa-products]');
		const parked = Object.values(snap.parked.products).filter((x) => !snap!.products.some((p) => p.product_id === x.product.product_id));
		const variantsFor = (id: string) =>
			Object.values(snap!.parked.variants).filter((v) => v.product_id === id);
		const html = [
			...snap.products.map((p) => [p, 'active' as CatalogStatus] as const),
			...parked.map((x) => [x.product, x.status] as const),
		]
			.map(([p, st]) =>
				productRowHtml(p, st, ctx, {
					open: open.has(p.product_id),
					state: variants.get(p.product_id),
					parked: variantsFor(p.product_id),
				}),
			)
			.join('');
		if (products) {
			products.removeAttribute('data-sk');
			setRows(products, html);
			products.hidden = !html;
		}
		const pe = $<HTMLElement>('[data-sa-products-empty]');
		if (pe) pe.hidden = !!html;
	};

	const save = () => {
		try {
			localStorage.setItem(STORE_ADMIN_CACHE, JSON.stringify(snap));
		} catch {
			/* quota */
		}
	};

	const fail = (e: unknown) =>
		e instanceof HttpError ? errorText(e.status, e.message) : e instanceof Error ? e.message : 'Request failed';

	const withToken = async () => {
		const token = await deps.token();
		if (!token) throw new HttpError(401, '');
		return token;
	};

	const loadOrders = async (token: string): Promise<StaffOrder[]> =>
		StoreStaffOrderSchema.array().parse(
			await deps.call<unknown>('GET', `/api/v1/store/staff/orders?limit=${ORDER_LIMIT}`, token),
		);

	const loadVariants = async (p: StoreProduct, token: string) => {
		try {
			const d: StoreProductDetail = StoreProductDetailSchema.parse(
				await deps.call<unknown>('GET', `/api/v1/store/products/${encodeURIComponent(p.slug)}`, token),
			);
			variants.set(p.product_id, d.variants);
		} catch (e) {
			// A hidden product has no public detail, so its live variants
			// cannot be read; only what was parked here shows.
			variants.set(p.product_id, e instanceof HttpError && e.status === 404 ? [] : { error: fail(e) });
		}
	};

	const load = async (id: string) => {
		try {
			const token = await withToken();
			if (disposed || uid !== id) return;
			const [orders, products] = await Promise.all([
				loadOrders(token),
				deps
					.call<unknown>('GET', '/api/v1/store/products', token)
					.then((r): StoreProduct[] => StoreProductSchema.array().parse(r))
					.catch((e) => {
					errs.products = fail(e);
					return null;
				}),
			]);
			if (disposed || uid !== id) return;
			const prev = snap?.user_id === id ? snap : null;
			const parked = prev?.parked ?? emptyParked();
			if (products) {
				errs.products = null;
				for (const p of products) delete parked.products[p.product_id];
			}
			snap = { user_id: id, orders, products: products ?? prev?.products ?? [], parked };
			errs.queue = null;
			setView('ready');
			save();
		} catch (e) {
			if (disposed || uid !== id) return;
			if (e instanceof HttpError && e.status === 403) {
				snap = null;
				try {
					localStorage.removeItem(STORE_ADMIN_CACHE);
				} catch {
					/* unavailable */
				}
				return setView('forbidden');
			}
			errs.queue = snap ? `Showing the last saved copy. ${fail(e)}` : fail(e);
			setView('ready');
		}
		paint();
	};

	const seed = (id: string) => {
		try {
			const c = JSON.parse(localStorage.getItem(STORE_ADMIN_CACHE) || 'null') as Snap | null;
			if (c?.user_id === id && Array.isArray(c.orders) && Array.isArray(c.products))
				snap = { ...c, parked: c.parked ?? emptyParked() };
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
		if (uid === id) return;
		uid = id;
		seed(id);
		// A saved copy means this account was staff last time; anyone else
		// waits on the staff check before the queue is drawn.
		if (snap) setView('ready');
		paint();
		void load(id);
	};

	const run = async (busy: string, section: 'queue' | 'products', fn: (token: string) => Promise<void>) => {
		if (ctx.busy || !uid) return;
		const id = uid;
		ctx.busy = busy;
		ctx.armed = null;
		errs[section] = null;
		paint();
		try {
			await fn(await withToken());
		} catch (e) {
			if (e instanceof HttpError && e.status === 403) {
				ctx.busy = null;
				return setView('forbidden');
			}
			errs[section] = fail(e);
		}
		ctx.busy = null;
		if (disposed || uid !== id) return;
		save();
		paint();
	};

	const orderAction = (orderId: number, fn: (token: string) => Promise<unknown>) =>
		run(`order:${orderId}`, 'queue', async (token) => {
			try {
				await fn(token);
			} finally {
				if (snap) snap = { ...snap, orders: await loadOrders(token).catch(() => snap!.orders) };
			}
		});

	const advance = (orderId: number, to: OrderStatus, tracking?: Tracking) =>
		orderAction(orderId, async (token) => {
			const body: StoreAdvanceOrderRequest = { to_status: to, ...(tracking ? { tracking } : {}) };
			await deps.call('POST', `/api/v1/store/staff/orders/${orderId}/advance`, token, body);
			if (to === 'shipped') ctx.shipping = null;
		});

	const findProduct = (id: string) =>
		snap?.products.find((p) => p.product_id === id) ?? snap?.parked.products[id]?.product ?? null;

	const findVariant = (id: string) => {
		for (const [pid, st] of variants)
			if (Array.isArray(st)) {
				const v = st.find((x) => x.variant_id === id);
				if (v) return { product_id: pid, variant: v };
			}
		const parked = snap?.parked.variants[id];
		return parked ? { product_id: parked.product_id, variant: parked.variant } : null;
	};

	const setProduct = (id: string, status: CatalogStatus) => {
		const p = findProduct(id);
		if (!p) return;
		void run(`product:${id}`, 'products', async (token) => {
			await deps.call('POST', `/api/v1/store/staff/products/${encodeURIComponent(id)}/status`, token, { status });
			if (!snap) return;
			const products = snap.products.filter((x) => x.product_id !== id);
			const parked = { ...snap.parked, products: { ...snap.parked.products } };
			if (status === 'active') {
				delete parked.products[id];
				products.push(p);
			} else parked.products[id] = { status, product: p };
			snap = { ...snap, products, parked };
		});
	};

	const setVariant = (id: string, status: CatalogStatus) => {
		const found = findVariant(id);
		if (!found) return;
		void run(`variant:${id}`, 'products', async (token) => {
			await deps.call('POST', `/api/v1/store/staff/variants/${encodeURIComponent(id)}/status`, token, { status });
			if (!snap) return;
			const parked = { ...snap.parked, variants: { ...snap.parked.variants } };
			const st = variants.get(found.product_id);
			const live = Array.isArray(st) ? st.filter((v) => v.variant_id !== id) : [];
			if (status === 'active') {
				delete parked.variants[id];
				live.push(found.variant);
			} else parked.variants[id] = { status, product_id: found.product_id, variant: found.variant };
			if (Array.isArray(st) || status === 'active') variants.set(found.product_id, live);
			snap = { ...snap, parked };
		});
	};

	const statusOf = (productId: string): CatalogStatus =>
		snap?.products.some((p) => p.product_id === productId) ? 'active' : (snap?.parked.products[productId]?.status ?? 'active');

	const edit = (t: EditTarget) => root.dispatchEvent(new CustomEvent<EditTarget>(EDIT_EVENT, { detail: t, bubbles: true }));

	const openVariants = (p: StoreProduct) => {
		open.add(p.product_id);
		variants.set(p.product_id, 'loading');
		void withToken()
			.then((token) => loadVariants(p, token))
			.catch((err) => variants.set(p.product_id, { error: fail(err) }))
			.finally(() => !disposed && paint());
	};

	const onSaved = (e: Event) => {
		const s = (e as CustomEvent<Saved>).detail;
		if (!snap || !uid) return;
		const parked: Parked = { products: { ...snap.parked.products }, variants: { ...snap.parked.variants } };
		if (s.kind === 'product') {
			const prev = findProduct(s.id);
			const { status, ...fields } = s.body;
			const product: StoreProduct = {
				product_id: s.id,
				currency: 'credits',
				variant_count: 0,
				created_at: new Date().toISOString(),
				...prev,
				...fields,
				description: fields.description ?? null,
			};
			if (status === 'active') delete parked.products[s.id];
			else parked.products[s.id] = { status, product };
			snap = { ...snap, products: snap.products.filter((p) => p.product_id !== s.id || status === 'active'), parked };
		} else {
			const { status, ...fields } = s.body;
			const variant = { variant_id: s.id, ...fields, stock: fields.stock ?? null };
			if (status === 'active') delete parked.variants[s.id];
			else parked.variants[s.id] = { status, product_id: s.product_id, variant };
			snap = { ...snap, parked };
			const p = findProduct(s.product_id);
			if (p) openVariants(p);
		}
		save();
		void load(uid);
	};

	// Refund and retire take a second click; anything else clicked in
	// between stands the first one down.
	const CONFIRM = new Set(['refund', 'retire-product', 'retire-variant']);

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const f = t.closest<HTMLElement>('[data-sa-filter]');
		const b = t.closest<HTMLButtonElement>('[data-sa-act]');
		const key = b ? `${b.dataset['saAct']}:${b.dataset['saId']}` : null;
		const wasArmed = ctx.armed;
		if (ctx.armed && ctx.armed !== key) {
			ctx.armed = null;
			paint();
		}
		if (f) {
			filter = f.dataset['saFilter'] as QueueFilter;
			for (const x of root.querySelectorAll<HTMLElement>('[data-sa-filter]'))
				x.setAttribute('aria-pressed', String(x === f));
			return paint();
		}
		if (t.closest('[data-sa-refresh]') && uid) {
			variants.clear();
			open.clear();
			return void load(uid);
		}
		if (t.closest('[data-sa-retry]') && uid) return void load(uid);
		if (!b || ctx.busy) return;
		const act = b.dataset['saAct']!;
		const id = b.dataset['saId']!;
		if (CONFIRM.has(act) && wasArmed !== key) {
			ctx.armed = key;
			return paint();
		}
		switch (act) {
			case 'pod':
				return void orderAction(Number(id), (token) =>
					deps.call('POST', `/api/v1/store/staff/orders/${id}/submit-pod`, token),
				);
			case 'advance':
				return void advance(Number(id), b.dataset['saTo'] as OrderStatus);
			case 'ship':
				ctx.shipping = Number(id);
				paint();
				return root.querySelector<HTMLInputElement>(`[data-sa-ship="${id}"] input`)?.focus();
			case 'unship':
				ctx.shipping = null;
				return paint();
			case 'refund':
				return void orderAction(Number(id), (token) =>
					deps.call('POST', `/api/v1/store/staff/orders/${id}/refund`, token, { reason: 'staff refund' }),
				);
			case 'variants': {
				if (open.delete(id)) return paint();
				open.add(id);
				const p = findProduct(id);
				if (p && !Array.isArray(variants.get(id))) openVariants(p);
				return paint();
			}
			case 'new-product':
				return edit({
					kind: 'product',
					product: null,
					status: 'active',
					taken: [...(snap?.products ?? []), ...Object.values(snap?.parked.products ?? {}).map((x) => x.product)].map((p) => p.slug),
				});
			case 'edit-product': {
				const p = findProduct(id);
				return p ? edit({ kind: 'product', product: p, status: statusOf(id) }) : undefined;
			}
			case 'add-variant': {
				const p = findProduct(id);
				if (!p) return;
				const st = variants.get(id);
				const skus = [
					...(Array.isArray(st) ? st : []),
					...Object.values(snap?.parked.variants ?? {})
						.filter((v) => v.product_id === id)
						.map((v) => v.variant),
				].map((v) => v.sku);
				return edit({ kind: 'variant', product: p, variant: null, status: 'active', taken: skus });
			}
			case 'edit-variant': {
				const found = findVariant(id);
				const p = found && findProduct(found.product_id);
				if (!found || !p) return;
				const status = snap?.parked.variants[id]?.status ?? 'active';
				return edit({ kind: 'variant', product: p, variant: found.variant, status });
			}
			case 'hide-product':
				return setProduct(id, 'hidden');
			case 'retire-product':
				return setProduct(id, 'retired');
			case 'live-product':
				return setProduct(id, 'active');
			case 'hide-variant':
				return setVariant(id, 'hidden');
			case 'retire-variant':
				return setVariant(id, 'retired');
			case 'live-variant':
				return setVariant(id, 'active');
		}
	};

	const onSubmit = (e: SubmitEvent) => {
		const form = (e.target as Element).closest<HTMLFormElement>('[data-sa-ship]');
		if (!form) return;
		e.preventDefault();
		const data = new FormData(form);
		const field = (k: string) => String(data.get(k) ?? '').trim() || null;
		const tracking: Tracking = { carrier: field('carrier'), number: field('number'), url: null };
		void advance(Number(form.dataset['saShip']), 'shipped', tracking);
	};

	root.addEventListener('click', onClick);
	root.addEventListener('submit', onSubmit);
	root.addEventListener(SAVED_EVENT, onSaved);

	const early = $auth.get();
	if (early.tone === 'auth' && early.id) seed(early.id);
	paint();

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		root.removeEventListener('submit', onSubmit);
		root.removeEventListener(SAVED_EVENT, onSaved);
		off?.();
	};
}
