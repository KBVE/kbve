import { esc } from './html';

export type { InventoryItem as Item } from '@kbve/proto/wallet-schema';
import type { InventoryItem as Item } from '@kbve/proto/wallet-schema';

const KIND_LABEL: Record<string, string> = {
	store_item: 'Store',
	mc_item: 'Minecraft',
};

export const kindLabel = (kind: string) =>
	KIND_LABEL[kind] ??
	kind.replace(/_item$/, '').replace(/_/g, ' ').replace(/^\w/, (c) => c.toUpperCase());

// A row without a title in its nbt names itself by ref, which is a slug.
export function itemName(i: { ref: string; nbt: Item['nbt'] }): string {
	const t = i.nbt?.['title'];
	if (typeof t === 'string' && t.trim()) return t.trim();
	const words = i.ref.replace(/^[a-z]+:/, '').replace(/[-_]+/g, ' ').trim();
	return words ? words.charAt(0).toUpperCase() + words.slice(1) : i.ref;
}

export const listed = (i: Item) => i.state === 'listing_escrow';

export function stats(items: readonly Item[]) {
	return {
		items: items.length,
		units: items.reduce((n, i) => n + Math.max(1, i.qty), 0),
		kinds: new Set(items.map((i) => i.kind)).size,
		listed: items.filter(listed).length,
	};
}

/** Kinds present, most held first, for the filter row. */
export function kinds(items: readonly Item[]): [string, number][] {
	const n = new Map<string, number>();
	for (const i of items) n.set(i.kind, (n.get(i.kind) ?? 0) + 1);
	return [...n].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
}

export type Pick = { kind: string; query: string };

export function visible(items: readonly Item[], pick: Pick): Item[] {
	const words = pick.query.toLowerCase().split(/\s+/).filter(Boolean);
	return items
		.filter((i) =>
			pick.kind === 'all' ? true : pick.kind === 'listed' ? listed(i) : i.kind === pick.kind,
		)
		.filter((i) => {
			if (!words.length) return true;
			const hay = `${itemName(i)} ${i.ref} ${kindLabel(i.kind)}`.toLowerCase();
			return words.every((w) => hay.includes(w));
		})
		.sort((a, b) => Date.parse(b.created_at) - Date.parse(a.created_at));
}

const day = (iso: string) => {
	const t = Date.parse(iso);
	return Number.isFinite(t)
		? new Date(t).toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' })
		: '';
};

export function itemHtml(i: Item, icons: Record<string, string> = {}): string {
	const icon = icons[i.kind] ?? icons['default'] ?? '';
	const qty = i.qty > 1 ? `<span class="iv-item__qty">× ${esc(i.qty.toLocaleString())}</span>` : '';
	const state = listed(i)
		? '<span class="bd-pill" data-tone="warn">Listed</span>'
		: '';
	const when = day(i.created_at);
	return `<li class="iv-item"${listed(i) ? ' data-listed' : ''}><div class="iv-item__top"><span class="iv-item__icon" aria-hidden="true">${icon}</span>${qty}</div><span class="iv-item__name">${esc(itemName(i))}</span><span class="iv-item__kind">${esc(kindLabel(i.kind))}</span><div class="iv-item__foot">${when ? `<time datetime="${esc(i.created_at)}">Since ${esc(when)}</time>` : ''}${state}</div></li>`;
}
