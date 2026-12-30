import { useEffect, useState } from 'react';
import { Stack, PressableSurface, Text, Badge, tokens } from '@kbve/astro/ui';
import { Skeleton } from '../components/ui';
import { fetchVerticals, type Vertical } from '../api/client';

export function BrowseView({
	selectedId,
	onSelect,
}: {
	selectedId?: number;
	onSelect: (v: Vertical) => void;
}) {
	const [verticals, setVerticals] = useState<Vertical[] | null>(null);
	const [error, setError] = useState<string | null>(null);

	useEffect(() => {
		let alive = true;
		fetchVerticals()
			.then((r) => alive && setVerticals(r.verticals))
			.catch((e) => alive && setError(String(e)));
		return () => {
			alive = false;
		};
	}, []);

	return (
		<Stack gap="lg">
			<Stack gap="xs">
				<Text variant="title">Browse verticals</Text>
				<Text tone="muted">Pick a discipline to find work.</Text>
			</Stack>

			{error ? (
				<Text tone="danger">Failed to load: {error}</Text>
			) : !verticals ? (
				<Stack direction="row" wrap gap="md">
					{[0, 1, 2].map((i) => (
						<Stack key={i} gap="sm" style={{ width: 260 }}>
							<Skeleton width="60%" height={20} />
							<Skeleton width="100%" />
							<Skeleton width="80%" />
						</Stack>
					))}
				</Stack>
			) : (
				<Stack direction="row" wrap gap="md">
					{verticals.map((v) => {
						const on = v.id === selectedId;
						return (
							<PressableSurface
								key={v.id}
								padded
								onClick={() => onSelect(v)}
								style={{
									width: 260,
									gap: tokens.space.sm,
									border: `1px solid ${on ? tokens.color.primary : 'transparent'}`,
								}}>
								<Stack
									direction="row"
									align="center"
									justify="space-between">
									<Text variant="subtitle" weight="bold">
										{v.label}
									</Text>
									<Badge label={v.slug} />
								</Stack>
								<Text tone="muted" variant="caption">
									{v.description || 'No description yet.'}
								</Text>
							</PressableSurface>
						);
					})}
				</Stack>
			)}
		</Stack>
	);
}
