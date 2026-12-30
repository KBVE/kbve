import { $auth } from '@kbve/droid/state/auth';
import { initSupa } from '@/lib/supa';
import { finder, setHtml, setRows, setText } from '../dashboard/binder';
import { heldKeys, idempotencyKey, outcomeUnknown } from '../market/sendOnce';
import * as api from './api';
import { priceChanged, type StoreEntitlement, type StoreItem, type StoreProductDetail } from './api';
import {
	BUY_UNKNOWN,
	SECOND_ORDER,
	buyErrorText,
	catalogNote,
	checkoutHtml,
	checkoutReady,
	fieldError,
	meterHtml,
	needsShipping,
	newCheckout,
	orderErrorText,
	orderQty,
	orderTotal,
	orderRowHtml,
	packsHtml,
	priceChangedText,
	productCellHtml,
	productHtml,
	qtyError,
	shelf,
	stillNeeded,
	submitText,
	tooDearText,
	topupErrorText,
	type Checkout,
	type MyStoreOrder,
	type Progress,
	type ShippingAddress,
	type StoreProduct,
} from './storeView';

export const WALLET_BROADCAST = 'kbve-wallet-sync';
export const HELD_ORDERS = 'kbve-store-orders';

/** Refusals that come after the wallet looked for the order's key, so an earlier try did not go through either. */
const NOT_PLACED = [400, 402, 409, 422];

/** The price on the button that was pressed. */
interface Shown {
	expected_total: number;
	expected_currency: StoreProduct['currency'];
}

export interface StoreDeps {
	catalog: () => Promise<StoreProduct[]>;
	myEntitlements: () => Promise<StoreEntitlement[]>;
	myOrders: () => Promise<MyStoreOrder[]>;
	buyProduct: (slug: string, body: { idempotency_key: string } & Shown) => Promise<StoreItem>;
	productDetail: (slug: string) => Promise<StoreProductDetail>;
	buyPhysical: (
		variantId: string,
		body: { qty: number; shipping_address: ShippingAddress; idempotency_key: string } & Shown,
	) => Promise<{ order_id: number }>;
	topupCheckout: (packId: string) => Promise<{ checkout_url: string }>;
	redirect: (url: string) => void;
	walletRefresh: () => void;
	key: () => string;
	confirm: (text: string) => boolean;
}

export function notifyWalletRefresh(): void {
	if (typeof BroadcastChannel === 'undefined') return;
	try {
		const ch = new BroadcastChannel(WALLET_BROADCAST);
		ch.postMessage({ type: 'refresh' });
		ch.close();
	} catch {
		/* unavailable */
	}
}

const liveDeps: StoreDeps = {
	catalog: api.catalog,
	myEntitlements: api.myEntitlements,
	myOrders: api.myOrders,
	buyProduct: api.buyProduct,
	productDetail: api.productDetail,
	buyPhysical: api.buyPhysical,
	topupCheckout: api.topupCheckout,
	redirect: (url) => window.location.assign(url),
	walletRefresh: notifyWalletRefresh,
	key: idempotencyKey,
	confirm: (t) => window.confirm(t),
};

const statusOf = (e: unknown) => {
	const s = (e as { status?: unknown } | null)?.status;
	return typeof s === 'number' ? s : 0;
};
const codeOf = (e: unknown) => {
	const c = (e as { code?: unknown } | null)?.code;
	return typeof c === 'string' ? c : undefined;
};
const messageOf = (e: unknown) => (e instanceof Error ? e.message : '');

export function bindStore(
	root: HTMLElement,
	deps: StoreDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);

	let ready = false;
	let authed = false;
	let uid: string | null = null;
	let products: StoreProduct[] = [];
	let entitlements: StoreEntitlement[] = [];
	let orders: MyStoreOrder[] = [];
	let error: string | null = null;
	let loaded = false;
	let busySlug: string | null = null;
	let progress: (Progress & { slug: string }) | null = null;
	let packBusy: string | null = null;
	let packError: string | null = null;
	let checkout: Checkout | null = null;
	let disposed = false;
	let seq = 0;
	/** Counts the accounts, so that an answer for one is never shown to the next. */
	let session = 0;
	const keys = heldKeys(deps.key);
	/** Orders sent and not answered. */
	const sent = heldKeys(deps.key, HELD_ORDERS);

	const owns = (slug: string) => entitlements.some((e) => e.slug === slug);

	const ctxFor = (slug: string) => ({
		owned: owns(slug),
		authenticated: authed,
		busy: busySlug === slug,
		progress: progress?.slug === slug ? progress : null,
	});

	const paint = () => {
		if (disposed) return;
		root.dataset['sfView'] = ready && loaded ? 'ready' : 'loading';

		const packs = $('[data-sf-packs]');
		if (packs) setHtml(packs, packsHtml(ready && authed, packBusy));
		const packErr = $<HTMLElement>('[data-sf-pack-error]');
		if (packErr) {
			packErr.hidden = !packError;
			setText(packErr, packError ?? '');
		}
		const packWait = $<HTMLElement>('[data-sf-pack-wait]');
		if (packWait) packWait.hidden = packBusy === null;
		const guest = $<HTMLElement>('[data-sf-pack-guest]');
		if (guest) guest.hidden = !ready || authed;

		const err = $<HTMLElement>('[data-sf-error]');
		if (err) {
			err.hidden = !error;
			setText(err.querySelector('[data-sf-error-text]'), error ?? '');
		}

		if (!ready) return;
		const { featured, rest } = shelf(products);

		const feat = $<HTMLElement>('[data-sf-featured]');
		if (feat) {
			feat.hidden = !featured;
			if (featured) {
				feat.toggleAttribute('data-locked', !owns(featured.slug));
				const slot = feat.querySelector('[data-sf-featured-product]');
				if (slot) setHtml(slot, productHtml(featured, ctxFor(featured.slug)));
			}
		}

		const note = catalogNote(loaded, products);
		const head = $<HTMLElement>('[data-sf-all-head]');
		if (head) head.hidden = note !== 'all';
		const only = $<HTMLElement>('[data-sf-solo]');
		if (only) only.hidden = note !== 'only';
		const empty = $<HTMLElement>('[data-sf-empty]');
		if (empty) empty.hidden = note !== 'empty';

		const grid = $<HTMLElement>('[data-sf-products]');
		if (grid) {
			if (loaded) grid.removeAttribute('data-sk');
			setRows(grid, rest.map((p) => productCellHtml(p, ctxFor(p.slug))).join(''));
			grid.hidden = loaded && !rest.length;
		}

		const ord = $<HTMLElement>('[data-sf-orders-section]');
		if (ord) ord.hidden = !orders.length;
		const list = $('[data-sf-orders]');
		if (list) setRows(list, orders.map(orderRowHtml).join(''));
	};

	const load = async () => {
		const n = ++seq;
		try {
			const p = await deps.catalog();
			if (disposed || n !== seq) return;
			products = p;
			error = null;
		} catch (e) {
			if (disposed || n !== seq) return;
			error = messageOf(e) || 'load failed';
		}
		loaded = true;
		paint();
		if (authed) {
			const [ents, ords] = await Promise.all([
				deps.myEntitlements().catch(() => entitlements),
				deps.myOrders().catch(() => orders),
			]);
			if (disposed || n !== seq) return;
			entitlements = ents;
			orders = ords;
		} else {
			entitlements = [];
			orders = [];
		}
		paint();
	};

	const buyDigital = async (slug: string) => {
		const p = products.find((x) => x.slug === slug);
		if (!p) return;
		const mine = session;
		busySlug = slug;
		error = null;
		progress = { slug, activeIndex: 0, status: 'running' };
		paint();
		let failed: string | null = null;
		let reread = true;
		try {
			await deps.buyProduct(slug, { idempotency_key: keys.of(slug), expected_total: p.price, expected_currency: p.currency });
			if (mine !== session) return;
			keys.drop(slug);
			progress = { slug, activeIndex: 1, status: 'running' };
			paint();
		} catch (e) {
			if (mine !== session) return;
			const lost = outcomeUnknown(e);
			const now = priceChanged(e);
			failed = lost ? BUY_UNKNOWN : now ? priceChangedText(now) : buyErrorText(statusOf(e), messageOf(e));
			reread = lost || statusOf(e) === 409;
			if (now || statusOf(e) === 409) keys.drop(slug);
			if (now) products = products.map((x) => (x.slug === slug ? { ...x, price: now.total, currency: now.currency } : x));
			if (statusOf(e) === 402) {
				const fresh = await deps.catalog().catch(() => products);
				if (mine !== session) return;
				products = fresh;
				const q = fresh.find((x) => x.slug === slug);
				if (q && (q.price !== p.price || q.currency !== p.currency)) failed = tooDearText(q.price, q.currency);
			}
		}
		if (reread) {
			deps.walletRefresh();
			const held = await deps.myEntitlements().catch(() => entitlements);
			if (mine !== session) return;
			entitlements = held;
		}
		progress = failed && !owns(slug) ? { slug, activeIndex: 0, status: 'error', error: failed } : { slug, activeIndex: 2, status: 'done' };
		busySlug = null;
		paint();
	};

	const buyCredits = async (packId: string) => {
		const mine = session;
		packBusy = packId;
		packError = null;
		paint();
		try {
			const { checkout_url } = await deps.topupCheckout(packId);
			if (mine === session) deps.redirect(checkout_url);
		} catch (e) {
			if (mine !== session) return;
			packError = topupErrorText(statusOf(e), messageOf(e));
			packBusy = null;
			paint();
		}
	};

	const coSection = () => $<HTMLElement>('[data-sf-checkout]');
	const coBody = () => $<HTMLElement>('[data-sf-co-body]');

	const renderCheckout = () => {
		const sec = coSection();
		if (!sec) return;
		sec.hidden = !checkout;
		const body = coBody();
		if (body) setHtml(body, checkout ? checkoutHtml(checkout, sent.size() > 0) : '');
	};

	const refreshCheckout = () => {
		const c = checkout;
		const form = $<HTMLFormElement>('[data-sf-co-form]');
		if (!c || !form) return;
		const meter = form.querySelector('[data-sf-co-meter]');
		if (meter) setHtml(meter, meterHtml(c));
		for (const el of form.querySelectorAll<HTMLElement>('[data-sf-err]')) {
			const k = el.dataset['sfErr'] as keyof ShippingAddress;
			const msg = fieldError(c, k);
			setText(el, msg);
			form.querySelector(`[name="${k}"]`)?.toggleAttribute('aria-invalid', !!msg);
		}
		setText(form.querySelector('[data-sf-qty-err]'), qtyError(c));
		const submit = form.querySelector<HTMLButtonElement>('button[type="submit"]');
		if (submit) {
			submit.disabled = c.busy || !checkoutReady(c);
			setText(submit, submitText(c));
		}
		setText(form.querySelector('[data-sf-co-needed]'), stillNeeded(c));
	};

	const openCheckout = (slug: string) => {
		if (checkout?.busy) return;
		const p = products.find((x) => x.slug === slug);
		const c = newCheckout(slug, p?.title ?? slug, p?.currency);
		checkout = c;
		renderCheckout();
		coSection()?.scrollIntoView?.({ block: 'start', behavior: 'smooth' });
		deps
			.productDetail(slug)
			.then((d) => {
				c.currency = d.product.currency;
				c.variants = d.variants ?? [];
				if (c.variants[0]) c.variantId = c.variants[0].variant_id;
			})
			.catch((e) => {
				c.loadError = messageOf(e) || 'load failed';
			})
			.finally(() => {
				if (checkout === c && !disposed) renderCheckout();
			});
	};

	const submitCheckout = async () => {
		const c = checkout;
		if (!c || c.busy || !checkoutReady(c)) return;
		const total = orderTotal(c);
		if (total === null) return;
		const shown = c.currency;
		const order = { qty: orderQty(c)!, shipping_address: c.addr };
		const what = [c.variantId, order];
		const retried = sent.has(what);
		if (!retried && sent.size() && !deps.confirm(SECOND_ORDER)) return;
		const mine = session;
		c.busy = true;
		c.error = null;
		c.phase = { activeIndex: 0, status: 'running' };
		renderCheckout();
		try {
			const res = await deps.buyPhysical(c.variantId, {
				...order,
				idempotency_key: sent.of(what),
				expected_total: total,
				expected_currency: shown,
			});
			if (mine !== session) return;
			sent.drop(what);
			c.phase = { activeIndex: 1, status: 'running' };
			deps.walletRefresh();
			c.done = res.order_id;
			void load();
			c.phase = { activeIndex: 2, status: 'done' };
		} catch (e) {
			if (mine !== session) return;
			if (outcomeUnknown(e)) {
				deps.walletRefresh();
				void load();
				c.phase = { activeIndex: 0, status: 'error', error: 'No answer came back' };
			} else {
				if (!retried || NOT_PLACED.includes(statusOf(e))) sent.drop(what);
				const now = priceChanged(e);
				c.error = now ? priceChangedText(now) : orderErrorText(statusOf(e), codeOf(e), messageOf(e));
				if (now) {
					c.currency = now.currency;
					c.variants = c.variants?.map((v) => (v.variant_id === c.variantId ? { ...v, price: now.unit_price } : v)) ?? null;
				}
				if (statusOf(e) === 402) {
					const d = await deps.productDetail(c.slug).catch(() => null);
					if (mine !== session) return;
					if (d) {
						c.currency = d.product.currency;
						c.variants = c.variants?.map((v) => d.variants.find((x) => x.variant_id === v.variant_id) ?? v) ?? null;
						const costs = orderTotal(c);
						if (costs !== null && (costs !== total || c.currency !== shown)) c.error = tooDearText(costs, c.currency);
					}
				}
				c.phase = { activeIndex: 0, status: 'error', error: c.error };
			}
		}
		c.busy = false;
		if (!disposed) renderCheckout();
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const buy = t.closest<HTMLButtonElement>('[data-sf-buy]');
		if (buy) {
			if (buy.disabled || busySlug) return;
			const slug = buy.dataset['sfBuy']!;
			const p = products.find((x) => x.slug === slug);
			return needsShipping(p?.fulfillment) ? openCheckout(slug) : void buyDigital(slug);
		}
		const pack = t.closest<HTMLButtonElement>('[data-sf-pack]');
		if (pack) {
			if (pack.disabled || packBusy) return;
			return void buyCredits(pack.dataset['sfPack']!);
		}
		if (t.closest('[data-sf-co-close]')) {
			if (checkout?.busy) return;
			checkout = null;
			return renderCheckout();
		}
		if (t.closest('[data-sf-retry]')) return void load();
	};

	const onInput = (e: Event) => {
		const el = e.target as HTMLInputElement | HTMLSelectElement;
		const c = checkout;
		if (!c || !el.closest('[data-sf-co-form]')) return;
		if (el.name === 'variant') c.variantId = el.value;
		else if (el.name === 'qty') c.qty = el.value;
		else if (el.name in c.addr) {
			const k = el.name as keyof ShippingAddress;
			c.addr = { ...c.addr, [k]: el.value };
			c.touched = { ...c.touched, [k]: true };
		} else return;
		refreshCheckout();
	};

	const onSubmit = (e: SubmitEvent) => {
		if (!(e.target as Element).closest('[data-sf-co-form]')) return;
		e.preventDefault();
		void submitCheckout();
	};

	root.addEventListener('click', onClick);
	root.addEventListener('input', onInput);
	root.addEventListener('change', onInput);
	root.addEventListener('submit', onSubmit);

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		const next = tone === 'auth' && id ? id : null;
		const first = !ready;
		ready = true;
		authed = next !== null;
		if (!first && next === uid) return paint();
		uid = next;
		session++;
		keys.owner(next);
		sent.owner(next);
		entitlements = [];
		orders = [];
		busySlug = null;
		progress = null;
		packBusy = null;
		packError = null;
		checkout = null;
		renderCheckout();
		paint();
		void load();
	};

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
		root.removeEventListener('input', onInput);
		root.removeEventListener('change', onInput);
		root.removeEventListener('submit', onSubmit);
		off?.();
	};
}
