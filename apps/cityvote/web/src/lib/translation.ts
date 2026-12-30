// What a translation must carry over from its original unchanged.

interface Piece {
	body?: string;
	data: {
		kind: string;
		topics: string[];
		developing: boolean;
		sources: { url: string }[];
		image?: { src?: string; unsplash?: string };
		updates: { date: Date }[];
	};
}

/** Every number in the text, sorted, with links and their addresses left out. */
export function figures(body: string): string[] {
	const text = body
		.replace(/\]\([^)]*\)/g, ']')
		.replace(/https?:\/\/\S+/g, '')
		.replace(/\b(?:creditUrl|src|href|url)="[^"]*"/g, '');
	return [...text.matchAll(/\d+(?:[.,]\d+)*/g)].map((m) => m[0].replace(/[.,]/g, '')).sort();
}

function differs(a: string[], b: string[]): string | undefined {
	const left = [...a];
	const extra: string[] = [];
	for (const x of b) {
		const i = left.indexOf(x);
		if (i >= 0) left.splice(i, 1);
		else extra.push(x);
	}
	const parts = [left.length && `missing ${left.join(', ')}`, extra.length && `added ${extra.join(', ')}`].filter(Boolean);
	return parts.length ? parts.join('; ') : undefined;
}

export function translationProblem(original: Piece, translation: Piece): string | undefined {
	const o = original.data;
	const t = translation.data;
	if (o.kind !== t.kind) return `its kind is ${t.kind}, the original's ${o.kind}`;
	if ([...o.topics].sort().join() !== [...t.topics].sort().join()) return 'its topics differ from the original\'s';
	if (o.developing !== t.developing) return 'it and its original disagree on whether the story is developing';
	const urls = (p: Piece) => p.data.sources.map((s) => s.url).sort();
	const sources = differs(urls(original), urls(translation));
	if (sources) return `its sources differ from the original's: ${sources}`;
	const pic = (p: Piece) => p.data.image?.src ?? p.data.image?.unsplash ?? '';
	if (pic(original) !== pic(translation)) return 'its image differs from the original\'s';
	const days = (p: Piece) => p.data.updates.map((u) => u.date.toISOString().slice(0, 10)).sort();
	const updates = differs(days(original), days(translation));
	if (updates) return `its updates differ from the original's: ${updates}`;
	const numbers = differs(figures(original.body ?? ''), figures(translation.body ?? ''));
	if (numbers) return `its figures differ from the original's: ${numbers}`;
	return undefined;
}
