import { z } from 'zod';
import {
	HealthStatusCodeSchema,
	SyncStatusCodeSchema,
	type HealthStatusCodeValue,
	type SyncStatusCodeValue,
} from '@kbve/devops/argocd';
import { peekStoredSession } from '@/lib/auth-peek';
import { getSupa, initSupa } from '@/lib/supa';

// The dashboard's Argo CD proxy: staff only, so anyone else gets nothing and
// the page stays as built. Which apps are degraded is not for the public page.
const APPLICATIONS = '/dashboard/argo/proxy/api/v1/applications';

const ApplicationsSchema = z.object({
	items: z
		.array(
			z.object({
				metadata: z.object({ name: z.string() }),
				status: z
					.object({
						sync: z
							.object({ status: SyncStatusCodeSchema.catch('Unknown') })
							.optional(),
						health: z
							.object({ status: HealthStatusCodeSchema.catch('Unknown') })
							.optional(),
					})
					.optional(),
			}),
		)
		.nullish(),
});

export type LiveApp = {
	sync: SyncStatusCodeValue;
	health: HealthStatusCodeValue;
};

export function liveFrom(body: unknown): Map<string, LiveApp> {
	const { items } = ApplicationsSchema.parse(body);
	return new Map(
		(items ?? []).map((a) => [
			a.metadata.name,
			{
				sync: a.status?.sync?.status ?? 'Unknown',
				health: a.status?.health?.status ?? 'Unknown',
			},
		]),
	);
}

export async function liveStatus(): Promise<Map<string, LiveApp> | undefined> {
	try {
		// Without a stored session the visitor cannot be staff; asking the
		// gateway anyway would boot it for every anonymous reader.
		if ((await peekStoredSession()) === 'absent') return undefined;
		await initSupa();
		const session = (
			await getSupa()
				.getSession()
				.catch(() => null)
		)?.session;
		if (!session?.access_token) return undefined;
		const res = await fetch(APPLICATIONS, {
			headers: { Authorization: `Bearer ${session.access_token}` },
			signal: AbortSignal.timeout(10000),
		});
		return res.ok ? liveFrom(await res.json()) : undefined;
	} catch {
		return undefined;
	}
}
