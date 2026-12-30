/**
 * OSRSLinkTooltip — Global tooltip for OSRS item links
 *
 * Shows an item preview (name, icon, stats) for every [data-osrs-tooltip]
 * link inside the OSRS panel, in the site's shared tooltip.
 *
 * When data-osrs-slug is present, the tooltip lazy-fetches the shared
 * /api/osrs.json manifest once and enriches the hover card with real
 * stats (members, value, highalch, slot) keyed by slug.
 */
import { useEffect, useState } from 'react';
import { TipCards } from '@kbve/astro/tooltip';
import './osrsLinkTooltip.css';

interface ManifestEntry {
	id: number;
	name: string;
	slug: string;
	icon: string;
	value: number;
	highalch: number | null;
	limit: number | null;
	members: boolean;
	slot?: string;
	weapon?: string;
	tags: string[];
}

interface ManifestPayload {
	count: number;
	items: ManifestEntry[];
}

interface TooltipData {
	name: string;
	icon: string;
	slug: string;
	members?: boolean;
	highalch?: number | null;
	value?: number;
	limit?: number | null;
	slot?: string;
	relationship?: string;
}

let manifestPromise: Promise<Map<string, ManifestEntry>> | null = null;

function loadManifest(): Promise<Map<string, ManifestEntry>> {
	if (manifestPromise) return manifestPromise;
	manifestPromise = fetch('/api/osrs.json')
		.then((r) => {
			if (!r.ok) throw new Error(`HTTP ${r.status}`);
			return r.json() as Promise<ManifestPayload>;
		})
		.then((payload) => {
			const map = new Map<string, ManifestEntry>();
			for (const item of payload.items) map.set(item.slug, item);
			return map;
		})
		.catch((err) => {
			manifestPromise = null;
			throw err;
		});
	return manifestPromise;
}

const RELATIONSHIP_LABELS: Record<string, { label: string; color: string }> = {
	upgrade: { label: 'Upgrade', color: '#22c55e' },
	downgrade: { label: 'Downgrade', color: '#ef4444' },
	product: { label: 'Product', color: '#3b82f6' },
	component: { label: 'Component', color: '#f97316' },
	variant: { label: 'Variant', color: '#a855f7' },
	'set-piece': { label: 'Set Piece', color: '#eab308' },
	alternative: { label: 'Alternative', color: '#64748b' },
};

function readAttrs(el: HTMLElement): TooltipData {
	const d = el.dataset;
	return {
		name: d.osrsName || el.textContent || '',
		icon: d.osrsIcon || '',
		slug: d.osrsSlug || '',
		members: d.osrsMembers !== undefined ? d.osrsMembers === 'true' : undefined,
		highalch: d.osrsHighalch ? parseInt(d.osrsHighalch, 10) : null,
		value: d.osrsValue ? parseInt(d.osrsValue, 10) : undefined,
		relationship: d.osrsRelationship || undefined,
	};
}

// Attributes on the link win; the manifest fills only what they leave out.
function OSRSCard({ el }: { el: HTMLElement }) {
	const [data, setData] = useState(() => readAttrs(el));

	useEffect(() => {
		const base = readAttrs(el);
		setData(base);
		if (!base.slug) return;
		let live = true;
		loadManifest()
			.then((map) => {
				const entry = map.get(base.slug);
				if (!live || !entry) return;
				setData({
					...base,
					name: base.name || entry.name,
					icon: base.icon || entry.icon,
					members: base.members ?? entry.members,
					highalch: base.highalch ?? entry.highalch,
					value: base.value ?? entry.value,
					limit: entry.limit,
					slot: entry.slot,
				});
			})
			.catch(() => {
				/* attribute-only values stand */
			});
		return () => {
			live = false;
		};
	}, [el]);

	const relInfo = data.relationship
		? RELATIONSHIP_LABELS[data.relationship]
		: null;
	const iconUrl = data.icon
		? `https://oldschool.runescape.wiki/images/${data.icon.replace(/ /g, '_')}`
		: null;

	return (
		<>
			{iconUrl && (
				<img
					src={iconUrl}
					alt=""
					width={32}
					height={32}
					style={{
						imageRendering: 'pixelated',
						flexShrink: 0,
					}}
				/>
			)}
			<div style={{ minWidth: 0 }}>
				<div
					style={{
						fontWeight: 600,
						fontSize: '0.8125rem',
						lineHeight: 1.2,
					}}>
					{data.name}
				</div>
				<div
					style={{
						display: 'flex',
						gap: '0.25rem',
						flexWrap: 'wrap',
						marginTop: '0.1875rem',
					}}>
					{relInfo && (
						<span
							style={{
								fontSize: '0.5625rem',
								fontWeight: 500,
								padding: '0.0625rem 0.25rem',
								borderRadius: '0.125rem',
								background: `${relInfo.color}33`,
								color: relInfo.color,
							}}>
							{relInfo.label}
						</span>
					)}
					{data.members !== undefined && (
						<span
							style={{
								fontSize: '0.5625rem',
								fontWeight: 700,
								padding: '0.0625rem 0.25rem',
								borderRadius: '0.125rem',
								background: data.members
									? 'rgba(245, 158, 11, 0.25)'
									: 'rgba(148, 163, 184, 0.25)',
								color: data.members ? '#fbbf24' : '#cbd5e1',
							}}>
							{data.members ? 'P2P' : 'F2P'}
						</span>
					)}
					{data.slot && (
						<span
							style={{
								fontSize: '0.5625rem',
								fontWeight: 600,
								padding: '0.0625rem 0.25rem',
								borderRadius: '0.125rem',
								background: 'rgba(56, 189, 248, 0.2)',
								color: '#7dd3fc',
							}}>
							{data.slot}
						</span>
					)}
				</div>
				{(data.highalch != null ||
					data.value !== undefined ||
					data.limit != null) && (
					<div
						style={{
							fontSize: '0.625rem',
							color: 'var(--sl-color-gray-3, #999)',
							marginTop: '0.1875rem',
							display: 'flex',
							gap: '0.5rem',
							flexWrap: 'wrap',
						}}>
						{data.value !== undefined && data.value > 0 && (
							<span>Value: {data.value.toLocaleString()} gp</span>
						)}
						{data.highalch != null && data.highalch > 0 && (
							<span>HA: {data.highalch.toLocaleString()} gp</span>
						)}
						{data.limit != null && (
							<span>GE: {data.limit.toLocaleString()}</span>
						)}
					</div>
				)}
			</div>
		</>
	);
}

export default function OSRSLinkTooltip() {
	return (
		<TipCards
			selector="[data-osrs-tooltip]"
			root=".osrs-panel"
			className="osrs-link-tooltip"
			side="right">
			{(el) => <OSRSCard key={el.dataset.osrsSlug || el.textContent} el={el} />}
		</TipCards>
	);
}
