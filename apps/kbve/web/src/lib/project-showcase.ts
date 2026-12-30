import { getCollection } from 'astro:content';
import type { Feature } from '@kbve/proto/article-schema';

interface Slot {
	name: string;
	file: string;
	width: number;
	height: number;
}
type Published = Record<string, { take: string; sha256: string } | undefined>;

const slotFiles = import.meta.glob<{ slots: Slot[] }>(
	'../../../../*/captures/slots.json',
	{ eager: true, import: 'default' },
);
const publishedFiles = import.meta.glob<Published>(
	'../../../../*/captures/published.json',
	{ eager: true, import: 'default' },
);

const projectOf = (path: string) => path.split('/').at(-3)!;

function captures(project: string) {
	const slots = Object.entries(slotFiles).find(([p]) => projectOf(p) === project)?.[1];
	const published = Object.entries(publishedFiles).find(([p]) => projectOf(p) === project)?.[1];
	if (!slots || !published) throw new Error(`apps/${project}/captures has no slots.json and published.json`);
	return { slots: new Map(slots.slots.map((s) => [s.name, s])), published };
}

export interface Shot {
	slot: string;
	src: string;
	width: number;
	height: number;
	alt: string;
}

/** A published slot's picture, served by the project's own site. */
export async function shot(project: string, site: string, slot: string): Promise<Shot> {
	const { slots, published } = captures(project);
	const at = slots.get(slot);
	const up = published[slot];
	if (!at || !up) throw new Error(`${project} has nothing published in slot ${slot}`);
	const [ref, name] = up.take.split('/');
	const media = (await getCollection('media')).find((m) => m.data.project === project && m.data.ref === ref);
	const take = media?.data.screenshot?.takes.find((t) => t.name === name);
	if (!take) throw new Error(`${project}: ${up.take} is published in ${slot}, and its media has no such take`);
	const src = new URL(`/shots/${at.file}?v=${up.sha256.slice(0, 12)}`, site).href;
	return { slot, src, width: at.width, height: at.height, alt: take.alt };
}

export async function features(project: string): Promise<Feature[]> {
	return (await getCollection('features'))
		.map((f) => f.data)
		.filter((f) => f.project === project)
		.sort((a, b) => a.order - b.order);
}
