import { useEffect, useState } from 'react';
import { Stack, Text, Badge } from '@kbve/astro/ui';
import { Skeleton } from '../components/ui';
import { Panel } from '../ui/Panel';
import { fetchTaxonomy, type TaxonomyItem, type Vertical } from '../api/client';

export type Selection = { kind: 'vertical'; vertical: Vertical } | null;

function Clock() {
	const [now, setNow] = useState(() => new Date());
	useEffect(() => {
		const t = setInterval(() => setNow(new Date()), 1000);
		return () => clearInterval(t);
	}, []);
	const day = now.toLocaleDateString(undefined, {
		weekday: 'long',
		day: 'numeric',
	});
	const time = now.toLocaleTimeString(undefined, {
		hour: '2-digit',
		minute: '2-digit',
	});
	return (
		<Panel gradient="accent" glow>
			<Text variant="caption" style={{ color: 'rgba(255,255,255,0.8)' }}>
				{day}
			</Text>
			<Text variant="display" weight="bold" style={{ color: '#fff' }}>
				{time}
			</Text>
		</Panel>
	);
}

function VerticalDetail({ vertical }: { vertical: Vertical }) {
	const [items, setItems] = useState<TaxonomyItem[] | null>(null);
	const [error, setError] = useState<string | null>(null);
	useEffect(() => {
		let alive = true;
		setItems(null);
		setError(null);
		fetchTaxonomy(vertical.id)
			.then((r) => alive && setItems(r.taxonomy))
			.catch((e) => alive && setError(String(e)));
		return () => {
			alive = false;
		};
	}, [vertical.id]);

	return (
		<Stack gap="md">
			<Stack gap="xs">
				<Text variant="title">{vertical.label}</Text>
				<Text tone="muted" variant="caption">
					{vertical.description || 'No description yet.'}
				</Text>
			</Stack>
			<Text variant="label" tone="muted">
				Taxonomy
			</Text>
			{error ? (
				<Text tone="danger" variant="caption">
					{error}
				</Text>
			) : !items ? (
				<Stack gap="xs">
					<Skeleton width="80%" />
					<Skeleton width="60%" />
					<Skeleton width="70%" />
				</Stack>
			) : items.length === 0 ? (
				<Text tone="faint" variant="caption">
					No taxonomy yet.
				</Text>
			) : (
				<Stack direction="row" wrap gap="xs">
					{items.map((t) => (
						<Badge key={t.id} label={t.label} />
					))}
				</Stack>
			)}
		</Stack>
	);
}

export function RightPanel({ selection }: { selection: Selection }) {
	if (selection) {
		return (
			<Stack gap="lg" style={{ flex: 1 }}>
				<Clock />
				<Panel style={{ flex: 1 }}>
					<VerticalDetail vertical={selection.vertical} />
				</Panel>
			</Stack>
		);
	}
	return (
		<Stack gap="lg" style={{ flex: 1 }}>
			<Clock />
		</Stack>
	);
}
