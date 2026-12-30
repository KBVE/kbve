import { useEffect, useState } from 'react';
import { TipCards } from '@kbve/astro/tooltip';
import { mcTextureUrls } from './texture';

type ManifestEntry = {
	id: number;
	ref: string;
	slug: string;
	display_name: string;
	category: string;
	rarity: string;
	stack_size: number;
	tier: string | null;
	tags: string[];
};

type ManifestPayload = { count: number; items: ManifestEntry[] };

let manifestPromise: Promise<Map<string, ManifestEntry>> | null = null;

function loadManifest(): Promise<Map<string, ManifestEntry>> {
	if (manifestPromise) return manifestPromise;
	manifestPromise = fetch('/api/mc-items.json')
		.then((r) => {
			if (!r.ok) throw new Error(`HTTP ${r.status}`);
			return r.json() as Promise<ManifestPayload>;
		})
		.then((payload) => {
			const map = new Map<string, ManifestEntry>();
			for (const it of payload.items) map.set(it.ref, it);
			return map;
		})
		.catch(() => new Map());
	return manifestPromise;
}

function MCCard({ el }: { el: HTMLElement }) {
	const ref = el.dataset.mcRef || '';
	const tagRef = el.dataset.mcTagRef || '';
	const qty = Math.max(1, parseInt(el.dataset.mcQty ?? '', 10) || 1);
	const [entry, setEntry] = useState<ManifestEntry | null>(null);

	useEffect(() => {
		setEntry(null);
		if (!ref) return;
		let live = true;
		void loadManifest().then((map) => {
			if (live) setEntry(map.get(ref) ?? null);
		});
		return () => {
			live = false;
		};
	}, [ref]);

	const data = { ref, tagRef, qty, entry };
	const label =
		data.entry?.display_name ||
		data.ref ||
		(data.tagRef ? `#${data.tagRef}` : 'Unknown');
	const tex = data.ref
		? mcTextureUrls(data.ref, data.entry?.category ?? null)
		: null;
	return (
		<>
			<header className="mc-link-tooltip__head">
				{tex && (
					<img
						className="mc-link-tooltip__icon"
						src={tex.primary}
						onError={(ev) => {
							const img = ev.currentTarget;
							if (img.dataset.fb === '1') return;
							img.dataset.fb = '1';
							img.src = tex.fallback;
						}}
						alt={label}
					/>
				)}
				<div>
					<div className="mc-link-tooltip__name">{label}</div>
					{data.qty > 1 && (
						<div className="mc-link-tooltip__qty">× {data.qty}</div>
					)}
				</div>
			</header>
			<dl className="mc-link-tooltip__rows">
				{data.entry?.category && (
					<div>
						<dt>Category</dt>
						<dd>{data.entry.category}</dd>
					</div>
				)}
				{data.entry?.tier && (
					<div>
						<dt>Tier</dt>
						<dd>{data.entry.tier}</dd>
					</div>
				)}
				{data.entry?.stack_size != null && (
					<div>
						<dt>Stack</dt>
						<dd>{data.entry.stack_size}</dd>
					</div>
				)}
				{data.entry?.rarity && data.entry.rarity !== 'common' && (
					<div>
						<dt>Rarity</dt>
						<dd>{data.entry.rarity}</dd>
					</div>
				)}
				{!data.entry && data.ref && (
					<div>
						<dt>Ref</dt>
						<dd>{data.ref}</dd>
					</div>
				)}
				{!data.entry && data.tagRef && (
					<div>
						<dt>Tag</dt>
						<dd>#{data.tagRef}</dd>
					</div>
				)}
			</dl>
		</>
	);
}

export function MCLinkTooltip() {
	return (
		<TipCards
			selector="[data-mc-tooltip]"
			root=".mcdb-panel"
			className="mc-link-tooltip">
			{(el) => (
				<MCCard key={`${el.dataset.mcRef}|${el.dataset.mcTagRef}`} el={el} />
			)}
		</TipCards>
	);
}

export default MCLinkTooltip;
