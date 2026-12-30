// The corrections a story carries in its text, read for the log.

export type FixKind = 'correction' | 'clarification' | 'update';

export interface Fix {
	date: string;
	kind: FixKind;
	text: string;
}

const KINDS: Record<string, FixKind> = { Correction: 'correction', Clarification: 'clarification', Update: 'update' };

const plain = (md: string) =>
	md
		.replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
		.replace(/<[^>]+>/g, '')
		.replace(/[*_`]/g, '')
		.replace(/\s+/g, ' ')
		.trim();

/** Every `<Correction>` in the body, in the order written. */
export function fixesIn(body: string): Fix[] {
	return [...body.matchAll(/<Correction\b([^>]*)>([\s\S]*?)<\/Correction>/g)].map((m) => {
		const attrs = m[1]!;
		const date = attrs.match(/\bdate="([^"]+)"/)?.[1];
		if (!date || Number.isNaN(new Date(date).getTime())) throw new Error(`a <Correction> needs a date="YYYY-MM-DD"`);
		const kind = attrs.match(/\bkind="(\w+)"/)?.[1] ?? 'Correction';
		if (!KINDS[kind]) throw new Error(`a <Correction> kind is Correction, Clarification or Update, not ${kind}`);
		const text = plain(m[2]!);
		if (!text) throw new Error(`the <Correction> of ${date} says nothing`);
		return { date: date.slice(0, 10), kind: KINDS[kind]!, text };
	});
}

/** Why a story's `updated` date is not accounted for, if it is not. */
export function updatedProblem(updated: Date | undefined, body: string): string | undefined {
	if (!updated) return undefined;
	const day = updated.toISOString().slice(0, 10);
	return fixesIn(body).some((f) => f.date === day) ? undefined : `it was updated on ${day}, and no <Correction date="${day}"> says what changed`;
}
