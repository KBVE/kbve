import { z } from 'astro/zod';

type Shape = z.core.$ZodType;

function dropped(raw: unknown, kept: unknown, at: (string | number)[] = []): (string | number)[][] {
	if (Array.isArray(raw) && Array.isArray(kept)) return raw.flatMap((r, i) => dropped(r, kept[i], [...at, i]));
	if (raw?.constructor !== Object || kept?.constructor !== Object) return [];
	const now = kept as Record<string, unknown>;
	return Object.entries(raw).flatMap(([k, v]) => (k in now ? dropped(v, now[k], [...at, k]) : [[...at, k]]));
}

/** A generated schema drops a key it does not know; this refuses it, so a misspelled one is seen. */
export function exact<S extends Shape>(schema: S) {
	return z.unknown().transform((raw, ctx): z.core.output<S> => {
		const read = z.safeParse(schema, raw);
		if (!read.success) {
			for (const issue of read.error.issues) ctx.issues.push({ ...issue, input: raw } as z.core.$ZodRawIssue);
			return z.NEVER;
		}
		for (const path of dropped(raw, read.data)) {
			ctx.issues.push({ code: 'custom', path, message: 'no such key in the proto', input: raw });
		}
		return read.data;
	});
}
