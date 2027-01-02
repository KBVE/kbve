function fourcc(s: string): number {
	return (
		((s.charCodeAt(0) << 24) |
			(s.charCodeAt(1) << 16) |
			(s.charCodeAt(2) << 8) |
			s.charCodeAt(3)) >>>
		0
	);
}

export const Domain = {
	COMBAT: fourcc('COMB'),
	DUNGEON: fourcc('DUNG'),
	WANDER: fourcc('WAND'),
	LOOT: fourcc('LOOT'),
	TREE: fourcc('TREE'),
	BUSH: fourcc('BUSH'),
} as const;

export function mulberry32(seed: number): () => number {
	let s = seed >>> 0;
	return () => {
		s = (s + 0x6d2b79f5) >>> 0;
		let t = s;
		t = Math.imul(t ^ (t >>> 15), t | 1) >>> 0;
		t = (t ^ (t + (Math.imul(t ^ (t >>> 7), t | 61) >>> 0))) >>> 0;
		return (t ^ (t >>> 14)) >>> 0;
	};
}

export function mix32(words: number[]): number {
	let h = 0x811c9dc5;
	for (const w of words) {
		const u = w >>> 0;
		for (let shift = 0; shift < 32; shift += 8) {
			h = (h ^ ((u >>> shift) & 0xff)) >>> 0;
			h = Math.imul(h, 0x01000193) >>> 0;
		}
	}
	return h >>> 0;
}

export function stream(
	root: number,
	domain: number,
	ctx: number[] = [],
): () => number {
	return mulberry32(mix32([root, domain, ...ctx]));
}

export function rollPct(
	root: number,
	domain: number,
	ctx: number[] = [],
): number {
	return stream(root, domain, ctx)() % 100;
}
