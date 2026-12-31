import { getEntry } from 'astro:content';
import { SlotSchema } from '@kbve/proto/media-schema';
import slotFile from '../../../../captures/slots.json';
import publishedFile from '../../../../captures/published.json';

const slots = new Map(slotFile.slots.map((s) => [s.name, SlotSchema.parse(s)]));
const published: Record<string, { take: string; sha256: string } | undefined> = publishedFile;

function at(name: string) {
	const slot = slots.get(name);
	if (!slot) throw new Error(`captures/slots.json has no slot named ${name}`);
	return slot;
}

/** Where a slot's picture is. Its path outlives the picture, so it carries its digest. */
export function address(name: string) {
	const up = published[name];
	return `/shots/${at(name).file}${up ? `?v=${up.sha256.slice(0, 12)}` : ''}`;
}

/** A slot's picture, and the words of the take that is up in it. */
export async function picture(name: string) {
	const { width, height } = at(name);
	const up = published[name];
	if (!up) throw new Error(`captures/published.json has nothing up in ${name}`);
	const [ref, called] = up.take.split('/');
	const entry = await getEntry('media', ref);
	const take = entry?.data.screenshot?.takes.find((t) => t.name === called);
	if (!take) throw new Error(`${up.take} is up in ${name}, and content/media has no such take`);
	return { src: address(name), width, height, alt: take.alt, line: take.line };
}
