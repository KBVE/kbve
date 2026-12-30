function slugFromName(name) {
	return name
		.toLowerCase()
		.replace(/[^a-z0-9]+/g, '-')
		.replace(/^-|-$/g, '');
}

/**
 * What each item is used to make, by the item's slug, from all items' recipes.
 *
 * @param {import('../data/schema').OSRSExtended[]} items
 * @returns {Map<string, import('../data/schema').OSRSUsedIn[]>}
 */
export function buildUsedInIndex(items) {
	const byId = new Map();
	const bySlug = new Map();

	for (const o of items) {
		if (!o?.id || !o?.slug) continue;
		byId.set(o.id, o);
		bySlug.set(o.slug, o);
	}

	function resolveMaterialSlug(matId, matName) {
		if (matId !== undefined) {
			const item = byId.get(matId);
			if (item) return item.slug;
		}
		const guess = slugFromName(matName);
		if (bySlug.has(guess)) return guess;
		return undefined;
	}

	function resolveProduct(productId, productName, fallback) {
		if (productId !== undefined) {
			const hit = byId.get(productId);
			if (hit) return { name: hit.name, id: hit.id, slug: hit.slug };
		}
		if (productName) {
			const guess = slugFromName(productName);
			const hit = bySlug.get(guess);
			if (hit) return { name: hit.name, id: hit.id, slug: hit.slug };
			return {
				name: productName,
				id: productId ?? fallback.id,
				slug: guess,
			};
		}
		return { name: fallback.name, id: fallback.id, slug: fallback.slug };
	}

	const index = new Map();
	const seen = new Map();

	for (const host of items) {
		if (!host?.recipes?.length) continue;

		for (const recipe of host.recipes) {
			if (!recipe.materials?.length) continue;

			const product = resolveProduct(
				recipe.product_id ?? undefined,
				recipe.product ?? undefined,
				host,
			);

			for (const mat of recipe.materials) {
				const matSlug = resolveMaterialSlug(mat.item_id, mat.item_name);
				if (!matSlug) continue;
				if (matSlug === product.slug) continue;

				const dedupeKey = `${product.slug}|${recipe.skill ?? ''}|${recipe.level ?? ''}|${mat.quantity ?? ''}`;
				let seenSet = seen.get(matSlug);
				if (!seenSet) {
					seenSet = new Set();
					seen.set(matSlug, seenSet);
				}
				if (seenSet.has(dedupeKey)) continue;
				seenSet.add(dedupeKey);

				const usedInEntry = {
					product: product.name,
					product_id: product.id,
					slug: product.slug,
					skill: recipe.skill ?? undefined,
					level: recipe.level ?? null,
					xp: recipe.xp ?? null,
					quantity: mat.quantity ?? 1,
					members_only: recipe.members_only ?? undefined,
				};

				const bucket = index.get(matSlug);
				if (bucket) bucket.push(usedInEntry);
				else index.set(matSlug, [usedInEntry]);
			}
		}
	}

	return index;
}
