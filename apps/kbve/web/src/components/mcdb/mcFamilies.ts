export interface FamilyRecord {
	slug: string;
	ref: string;
	name: string;
	category: string;
	href: string;
}

export interface Family {
	slug: string;
	name: string;
	members: FamilyRecord[];
}

const MIN_MEMBERS = 3;

/**
 * Families of three or more records sharing a trailing name (`*-bed`), or for
 * armor a leading material (`leather-*`). A slug in `taken` is left out.
 */
export function mcFamilies(
	records: readonly FamilyRecord[],
	taken: ReadonlySet<string>,
): Family[] {
	const groups = new Map<string, Map<string, FamilyRecord>>();
	const material = new Set<string>();
	const add = (key: string, record: FamilyRecord) => {
		const group = groups.get(key) ?? new Map<string, FamilyRecord>();
		group.set(record.slug, record);
		groups.set(key, group);
	};
	for (const record of records) {
		const words = record.slug.split('-');
		for (let k = 1; k < words.length; k++) {
			add(words.slice(-k).join('-'), record);
		}
		if (record.category === 'armor' && words.length > 1) {
			const key = `${words[0]}-armor`;
			material.add(key);
			add(key, record);
		}
	}

	const out: Family[] = [];
	for (const [slug, group] of groups) {
		if (group.size < MIN_MEMBERS || taken.has(slug)) continue;
		const members = [...group.values()];
		// `box` is every shulker box, but `shulker-box` is their own page.
		if (!material.has(slug) && commonSuffix(members) !== slug) continue;
		members.sort((a, b) => a.name.localeCompare(b.name));
		out.push({ slug, name: titleCase(slug), members });
	}
	return out.sort((a, b) => a.slug.localeCompare(b.slug));
}

function commonSuffix(members: readonly FamilyRecord[]): string {
	const split = members.map((m) => m.slug.split('-').reverse());
	const shared: string[] = [];
	for (let i = 0; split.every((w) => i < w.length); i++) {
		const word = split[0][i];
		if (!split.every((w) => w[i] === word)) break;
		shared.unshift(word);
	}
	return shared.join('-');
}

/** The slug kbve-web's server builds a display name's redirect under. */
export function nameSlug(name: string): string {
	return name
		.toLowerCase()
		.split(/[^\p{L}\p{N}]+/u)
		.filter(Boolean)
		.join('-');
}

const titleCase = (slug: string): string =>
	slug.replace(
		/(^|-)(\w)/g,
		(_, sep: string, c: string) => `${sep ? ' ' : ''}${c.toUpperCase()}`,
	);
