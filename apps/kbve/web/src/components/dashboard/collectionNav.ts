import type {
	BreadcrumbCrumb,
	DashboardNavGroup,
	DashboardNavItem,
} from './dashboardNav';
import { buildBreadcrumbIn } from './dashboardNav';

export interface CollectionSection {
	prefix: string;
	label: string;
	/** The landing is a page in src/pages, so no doc carries its id. */
	paged?: boolean;
}

// Directories with no hand-authored nav module. Starlight's `autogenerate`
// cannot list them: it walks `filePath` under src/content/docs, and these load
// from the repo's docs/ tree.
export const COLLECTION_SECTIONS: CollectionSection[] = [
	{ prefix: 'project', label: 'Projects' },
	{ prefix: 'gdd', label: 'Game Design' },
	{ prefix: 'crypto', label: 'Crypto' },
	{ prefix: 'guides', label: 'Guides' },
	{ prefix: 'recipe', label: 'Recipes' },
	{ prefix: 'blog', label: 'Blog' },
	{ prefix: 'questdb', label: 'Quest Database' },
	{ prefix: 'tiledb', label: 'Tile Database' },
	{ prefix: 'abilitydb', label: 'Ability Database' },
	{ prefix: 'spelldb', label: 'Spell Database' },
	{ prefix: 'statusdb', label: 'Status Database' },
	{ prefix: 'callingdb', label: 'Calling Database' },
	{ prefix: 'battledb', label: 'Battle Database' },
	{ prefix: 'ruledb', label: 'Rule Database' },
	{ prefix: 'professiondb', label: 'Profession Database' },
	{ prefix: 'workflowdb', label: 'Workflows' },
	{ prefix: 'vehicledb', label: 'Vehicle Database' },
	{ prefix: 'dialoguedb', label: 'Dialogue Database', paged: true },
];

export interface CollectionDoc {
	id: string;
	data: {
		title: string;
		sidebar?: { label?: string; order?: number };
	};
}

const humanize = (slug: string): string =>
	slug
		.split('-')
		.map((w) => (w ? w[0].toUpperCase() + w.slice(1) : w))
		.join(' ');

interface Ranked extends DashboardNavItem {
	order: number;
}

const byOrder = (a: Ranked, b: Ranked) =>
	a.order - b.order || a.label.localeCompare(b.label);

export const collectionRoot = (
	section: CollectionSection,
	docs: CollectionDoc[],
): DashboardNavItem => {
	const hasIndex =
		section.paged || docs.some((d) => d.id === section.prefix);
	const first = docs.find((d) => d.id !== section.prefix);
	return {
		label: section.label,
		href: hasIndex || !first ? `/${section.prefix}/` : `/${first.id}/`,
	};
};

export const buildCollectionNav = (
	section: CollectionSection,
	docs: CollectionDoc[],
): DashboardNavGroup[] => {
	const ids = new Set(docs.map((d) => d.id));
	const groups = new Map<string, Ranked[]>();
	for (const doc of docs) {
		const rest = doc.id.slice(section.prefix.length + 1);
		if (!rest) continue;
		const parts = rest.split('/');
		const key = parts.length > 1 ? parts[0] : '';
		// A subdirectory's own index is its group's landing, not a row in it.
		if (!key && docs.some((d) => d.id.startsWith(`${doc.id}/`))) continue;
		const items = groups.get(key) ?? [];
		items.push({
			label: doc.data.sidebar?.label || doc.data.title,
			href: `/${doc.id}/`,
			order: doc.data.sidebar?.order ?? Number.MAX_SAFE_INTEGER,
		});
		groups.set(key, items);
	}
	return [...groups.entries()]
		.sort(([a], [b]) => (a ? (b ? a.localeCompare(b) : 1) : -1))
		.map(([key, items]) => {
			const landing = `${section.prefix}/${key}`;
			return {
				label: key ? humanize(key) : section.label,
				href: key && ids.has(landing) ? `/${landing}/` : undefined,
				items: items
					.sort(byOrder)
					.map(({ label, href }) => ({ label, href })),
			};
		});
};

export const buildCollectionBreadcrumb = (
	root: DashboardNavItem,
	entries: DashboardNavGroup[],
	pathname: string,
): BreadcrumbCrumb[] => buildBreadcrumbIn(entries, root, pathname);
