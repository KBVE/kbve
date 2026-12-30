/**
 * The last step every variant goes through, in a generator and again in the
 * merger for variants it moved: normalise the SVG, read `render` and `style`
 * from it, drop 16px where it blurs, and flag trademarks. One function, so
 * a variant the merger touches comes out the way its generator wrote it.
 */
import { isTrademark } from './brand.mjs';
import { bodyKey, deriveRender, normaliseSvg, sizesFor } from './svg-normalise.mjs';

// Multicolour logo packs: black in them is a brand colour, not ink.
const MULTICOLOUR_PACKS = new Set(['logos', 'devicon']);

// Iconify bundles mix outline, filled and duotone glyphs, so their style is
// read from the drawing rather than the pack.
export const ICONIFY_PACKS = new Set([
	'heroicons',
	'octicons',
	'iconoir',
	'material-symbols',
	'fluent',
	'mdi',
	'akar-icons',
	'radix-icons',
	'lucide-lab',
	'solar',
	'mingcute',
	'logos',
	'devicon',
	'carbon',
]);

export const PACK_SIZES = {
	'game-icons': [24, 32, 48, 64],
	default: [16, 20, 24, 32],
};

export function finishVariant({
	svg,
	pack,
	slug,
	termRef,
	variantRef,
	style,
	render,
	viewbox,
	sizes = PACK_SIZES[pack] ?? PACK_SIZES.default,
	tags = [],
}) {
	const { svg: clean, report } = normaliseSvg(svg, {
		monochrome: !MULTICOLOUR_PACKS.has(pack),
		idPrefix: `ri-${termRef}-${variantRef}-`,
	});
	const derived = deriveRender(clean, render, {
		style,
		deriveStyle: ICONIFY_PACKS.has(pack),
		slug,
	});
	const trademark = isTrademark(pack, slug);
	return {
		svg: clean,
		style: derived.style,
		render: derived.render,
		sizes: sizesFor(clean, sizes, viewbox),
		tags: [...tags.filter((t) => t !== 'trademark'), ...(trademark ? ['trademark'] : [])],
		trademark,
		report,
	};
}

/** Drop variants whose drawing an earlier variant of the term already has. */
export function dedupeByBody(variants, svgOf = (v) => v.svg_body) {
	const seen = new Set();
	return variants.filter((v) => {
		const key = bodyKey(svgOf(v));
		if (seen.has(key)) return false;
		seen.add(key);
		return true;
	});
}

export function renderYaml(render) {
	return (
		'    render:\n' +
		Object.entries(render)
			.map(([k, v]) => `      ${k}: ${v}\n`)
			.join('')
	);
}

export function flowList(items) {
	return `[${items.join(', ')}]`;
}
