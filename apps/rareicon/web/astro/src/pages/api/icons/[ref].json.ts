import type { APIRoute, GetStaticPaths } from 'astro';
import { getCollection, type CollectionEntry } from 'astro:content';
import { json } from '@/lib/api/json';

export const prerender = true;

/** What `getStaticPaths` hands each prerendered route. */
interface TermProps {
	entry: CollectionEntry<'docs'>;
}

/** An icon term is a docs entry the overlay schema filled in; a guide is not. */
function isIconTerm(entry: CollectionEntry<'docs'>): boolean {
	const id = entry.id.replace(/\.mdx?$/, '');
	if (!id.startsWith('icons/')) return false;
	if (id === 'icons/index') return false;
	if (id.startsWith('icons/category/')) return false;
	return Boolean(entry.data.ref) && Array.isArray(entry.data.icons);
}

export const getStaticPaths: GetStaticPaths = async () => {
	const docs = await getCollection('docs');
	return docs.filter(isIconTerm).map((entry) => ({
		params: { ref: entry.data.ref },
		props: { entry },
	}));
};

export const GET: APIRoute<TermProps, { ref: string }> = ({ props }) => {
	const data = props.entry.data;

	return json(
		{
			ref: data.ref,
			name: data.name ?? data.title,
			title: data.title,
			description: data.description,
			primary_category: data.primary_category,
			categories: data.categories ?? [],
			tags: data.tags ?? [],
			default_license: data.default_license,
			icons: data.icons ?? [],
			featured: data.featured ?? false,
			url: `https://rareicon.com/icons/${data.ref}/`,
		},
		{ pretty: true },
	);
};
