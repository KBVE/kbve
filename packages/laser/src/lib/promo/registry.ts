import type { AdCreative } from './types';

export function pickAd(
	ads: readonly AdCreative[],
	rand: () => number = Math.random,
): AdCreative | null {
	if (ads.length === 0) return null;
	const weights = ads.map((a) =>
		a.weight == null ? 1 : Math.max(0, a.weight),
	);
	const total = weights.reduce((s, w) => s + w, 0);
	if (total <= 0) return null;
	let roll = rand() * total;
	for (let i = 0; i < ads.length; i++) {
		roll -= weights[i];
		if (roll < 0) return ads[i];
	}
	return ads[ads.length - 1];
}

export class AdRegistry {
	private readonly ads = new Map<string, AdCreative>();

	register(...creatives: AdCreative[]): this {
		for (const c of creatives) this.ads.set(c.id, c);
		return this;
	}

	remove(id: string): this {
		this.ads.delete(id);
		return this;
	}

	clear(): this {
		this.ads.clear();
		return this;
	}

	list(): AdCreative[] {
		return [...this.ads.values()];
	}

	pick(rand: () => number = Math.random): AdCreative | null {
		return pickAd(this.list(), rand);
	}
}

export const laserAds = new AdRegistry();
