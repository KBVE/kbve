import {
	ErrorGroupsResponseSchema,
	type ErrorGroup,
	type ErrorGroupsRequest,
} from '@kbve/proto/clickhouse-schema';
import { createStreamSource } from '../createStreamSource';
import { chRead } from './chRead';
import type { StreamParams, StreamStore, StreamLens } from '../types';
import { Surface, Stack, Text, Badge, tokens } from '../_ui';

export interface ErrorGroupItem { id: string; namespace: string; service: string; signature: string; count: number; lastSeen: string; sample: string; }

function normalize(r: ErrorGroup): ErrorGroupItem {
	return {
		id: `${r.pod_namespace}:${r.signature.slice(0, 60)}`,
		namespace: r.pod_namespace,
		service: r.service,
		signature: r.signature,
		count: r.cnt,
		lastSeen: r.last_seen,
		sample: r.sample,
	};
}

export interface ErrorGroupsStreamOptions { getToken: () => Promise<string | null>; baseUrl?: string; pollMs?: number; }

export function createErrorGroupsStream(opts: ErrorGroupsStreamOptions): StreamStore<ErrorGroupItem> {
	const { getToken, baseUrl = '', pollMs = 30_000 } = opts;
	return createStreamSource<ErrorGroup, ErrorGroupItem>({
		key: 'clickhouse:error_groups',
		pollMs,
		cacheTtlMs: 60_000,
		initialParams: { minutes: 360, limit: 25 },
		id: (it) => it.id,
		signature: (it) => `${it.signature}|${it.count}`,
		normalize,
		fetch: async ({ signal }, params: StreamParams) => {
			const token = await getToken();
			const req: ErrorGroupsRequest = {};
			if (typeof params['minutes'] === 'number') req.minutes = params['minutes'];
			if (typeof params['limit'] === 'number') req.limit = params['limit'];
			if (typeof params['pod_namespace'] === 'string' && params['pod_namespace'] !== '') req.pod_namespace = params['pod_namespace'];
			return (await chRead(baseUrl, token, 'errors', req, ErrorGroupsResponseSchema, signal)).rows;
		},
	});
}

export const errorGroupsLens: StreamLens<ErrorGroupItem> = {
	searchText: (it) => `${it.namespace} ${it.service} ${it.signature}`,
	row: (it) => (
		<Surface style={{ padding: tokens.space.md }}>
			<Stack gap="xs">
				<Stack direction="row" gap="xs" align="center">
					<Badge label={`×${it.count}`} tone="danger" />
					<Text variant="caption" tone="faint">{it.namespace}{it.service ? ` / ${it.service}` : ''}</Text>
				</Stack>
				<Text variant="caption" numberOfLines={2}>{it.signature}</Text>
			</Stack>
		</Surface>
	),
};
