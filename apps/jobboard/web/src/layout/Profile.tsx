import { Stack, Text, Badge, Avatar, tokens } from '@kbve/astro/ui';
import { useQuery } from '@tanstack/react-query';
import { apiFetch } from '@kbve/droid';
import type { OwnerProfile } from '@kbve/proto/profile-schema';
import type { GetBalanceResponse } from '@kbve/proto/wallet-schema';
import { KBVE_API_URL, accessToken } from '../lib/session';
import { useKbveSession } from '../lib/auth';
import { Skeleton } from '../components/ui';
import { Coins, Gem } from 'lucide-react';
import { Panel } from '../ui/Panel';

function useKbveApi<T>(name: string, path: string) {
	const { userId } = useKbveSession();
	const q = useQuery({
		queryKey: ['kbve', name, userId],
		queryFn: async () =>
			apiFetch<T>(path, {
				apiBase: KBVE_API_URL,
				token: await accessToken(),
			}),
		enabled: !!userId,
	});
	return {
		data: q.data ?? null,
		loading: q.isPending,
		error: q.error ? q.error.message || 'Request failed' : null,
	};
}

function fmt(n: number): string {
	return n.toLocaleString();
}

export function WalletCard() {
	const { data, loading, error } = useKbveApi<GetBalanceResponse>(
		'wallet',
		'/api/v1/wallet/me/balance',
	);
	return (
		<Panel gradient="accent" glow style={{ gap: tokens.space.md }}>
			<Text variant="label" tone="muted">
				Wallet
			</Text>
			{error ? (
				<Text variant="caption" tone="danger">
					{error}
				</Text>
			) : loading || !data ? (
				<Stack direction="row" gap="lg">
					<Skeleton width={90} height={28} />
					<Skeleton width={90} height={28} />
				</Stack>
			) : (
				<Stack direction="row" gap="xl">
					<Stack direction="row" gap="sm" align="center">
						<Coins size={20} color={tokens.color.primary} />
						<Stack gap="xs">
							<Text variant="title" weight="bold">
								{fmt(data.credits)}
							</Text>
							<Text variant="caption" tone="faint">
								Credits
							</Text>
						</Stack>
					</Stack>
					<Stack direction="row" gap="sm" align="center">
						<Gem size={20} color={tokens.color.primary} />
						<Stack gap="xs">
							<Text variant="title" weight="bold">
								{fmt(data.khash)}
							</Text>
							<Text variant="caption" tone="faint">
								Khash
							</Text>
						</Stack>
					</Stack>
				</Stack>
			)}
		</Panel>
	);
}

export function Profile() {
	const { data, loading, error } = useKbveApi<OwnerProfile>(
		'profile',
		'/api/v1/profile/me',
	);
	const avatarUri =
		data?.discord?.avatar_url ??
		data?.github?.avatar_url ??
		data?.twitch?.avatar_url;

	return (
		<Stack gap="lg">
			<Panel pad={24}>
				{error ? (
					<Text tone="danger">{error}</Text>
				) : loading || !data ? (
					<Stack direction="row" gap="md" align="center">
						<Skeleton width={64} height={64} radius={32} />
						<Stack gap="xs" style={{ flex: 1 }}>
							<Skeleton width={160} height={22} />
							<Skeleton width={120} />
						</Stack>
					</Stack>
				) : (
					<Stack direction="row" align="center" gap="lg">
						<Avatar
							name={data.username ?? ''}
							uri={avatarUri ?? undefined}
							size={64}
						/>
						<Stack gap="xs" style={{ flex: 1 }}>
							<Text variant="title" weight="bold">
								@{data.username}
							</Text>
							<Stack direction="row" wrap gap="xs">
								{data.connected_providers?.map((p) => (
									<Badge key={p} label={p} />
								))}
							</Stack>
						</Stack>
					</Stack>
				)}
			</Panel>

			<WalletCard />
		</Stack>
	);
}
