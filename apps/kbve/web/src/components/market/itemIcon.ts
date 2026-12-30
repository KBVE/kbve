import { esc } from '../dashboard/html';

const MC_ASSET_VERSION = '1.21.5';
const MC_TEXTURE_BASE = `https://mcasset.cloud/${MC_ASSET_VERSION}/assets/minecraft/textures/item`;
const MC_BLOCK_BASE = `https://mcasset.cloud/${MC_ASSET_VERSION}/assets/minecraft/textures/block`;

// Textures that failed once, so a repaint renders the next one rather than failing again.
const dead = new Set<string>();

export function iconMeta(itemRef: Record<string, unknown> | null | undefined) {
	const r = itemRef ?? {};
	const kind = typeof r['kind'] === 'string' ? r['kind'] : 'generic';
	const id = typeof r['id'] === 'string' || typeof r['id'] === 'number' ? String(r['id']) : '';
	return { kind, id };
}

export function kindInitial(kind: string): string {
	if (kind === 'mc_item') return 'M';
	if (kind === 'rareicon_item') return 'R';
	if (kind === 'generic') return 'G';
	return kind.charAt(0).toUpperCase() || '?';
}

export function kindGradient(kind: string): string {
	switch (kind) {
		case 'mc_item':
			return 'linear-gradient(135deg, #16a34a 0%, #065f46 100%)';
		case 'rareicon_item':
			return 'linear-gradient(135deg, #a855f7 0%, #4c1d95 100%)';
		default:
			return 'linear-gradient(135deg, #475569 0%, #1e293b 100%)';
	}
}

/** Item texture first, block texture second: a block item has no item texture. */
export function iconCandidates(itemRef: Record<string, unknown> | null | undefined): string[] {
	const { kind, id } = iconMeta(itemRef);
	if (kind !== 'mc_item' || !id) return [];
	const clean = id.replace(/^minecraft:/, '').toLowerCase();
	return [`${MC_TEXTURE_BASE}/${clean}.png`, `${MC_BLOCK_BASE}/${clean}.png`];
}

export function placeholderHtml(itemRef: Record<string, unknown> | null | undefined, size: number): string {
	const { kind } = iconMeta(itemRef);
	return `<span class="kbve-item-icon kbve-item-icon--placeholder" style="width:${size}px;height:${size}px;background:${kindGradient(kind)}" aria-hidden="true"><span style="font-size:${Math.round(size * 0.42)}px">${esc(kindInitial(kind))}</span></span>`;
}

/** Decorative: the item's name always sits beside it. A texture that fails to load falls back by `data-icon-next`, then to the placeholder; `iconFallback` does the swap. */
export function itemIconHtml(itemRef: Record<string, unknown> | null | undefined, size = 64): string {
	const [src, next] = iconCandidates(itemRef).filter((u) => !dead.has(u));
	if (!src) return placeholderHtml(itemRef, size);
	const { kind, id } = iconMeta(itemRef);
	return `<span class="kbve-item-icon kbve-item-icon--mc" style="width:${size}px;height:${size}px"><img src="${esc(src)}"${next ? ` data-icon-next="${esc(next)}"` : ''} data-icon-kind="${esc(kind)}" data-icon-id="${esc(id)}" alt="" width="${size}" height="${size}" loading="lazy" decoding="async"></span>`;
}

export function iconFallback(img: HTMLImageElement): void {
	dead.add(img.getAttribute('src') ?? '');
	const next = img.dataset['iconNext'];
	if (next) {
		delete img.dataset['iconNext'];
		img.src = next;
		return;
	}
	const box = img.closest('.kbve-item-icon');
	if (!box) return;
	const size = Number(img.getAttribute('width')) || 64;
	const ref = { kind: img.dataset['iconKind'] ?? 'generic', id: img.dataset['iconId'] ?? '' };
	const tpl = document.createElement('template');
	tpl.innerHTML = placeholderHtml(ref, size);
	box.replaceWith(tpl.content);
}
