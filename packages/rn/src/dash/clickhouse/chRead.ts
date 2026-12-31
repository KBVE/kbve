import type { z } from 'zod';
import { dashFetch, dashJson, dashHttpError } from '../dashFetch';

/** dashboard-proxy's kbve.clickhouse.v1 reads, one POST route each. */
export const CH_READS = '/dashboard/clickhouse/v1';

/** POSTs `body` to the read `route` and parses the answer with `schema`. */
export async function chRead<S extends z.ZodType>(
	baseUrl: string,
	token: string | null,
	route: string,
	body: object,
	schema: S,
	signal?: AbortSignal,
): Promise<z.infer<S>> {
	const label = `clickhouse:${route}`;
	const res = await dashFetch(`${baseUrl}${CH_READS}/${route}`, {
		method: 'POST',
		headers: {
			...(token ? { Authorization: `Bearer ${token}` } : {}),
			'Content-Type': 'application/json',
		},
		body: JSON.stringify(body),
		signal,
		label,
	});
	if (res.status === 403) throw dashHttpError(res, label, 'Access restricted');
	if (!res.ok) throw dashHttpError(res, label);
	return schema.parse(await dashJson<unknown>(res, label));
}
