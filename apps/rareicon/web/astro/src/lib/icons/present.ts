/**
 * What the catalog's pages print about a term and what its copy actions hand
 * over. Kept out of the components so the term page's script and the build
 * agree on the same strings.
 */

/** Upstream packs the codegen tags its variants with. */
export const PACK_TAGS = new Set([
	'lucide',
	'simple-icons',
	'phosphor',
	'tabler',
	'game-icons',
	'gamedev',
	'heroicons',
	'octicons',
	'iconoir',
	'carbon',
	'material-symbols',
	'fluent',
	'mdi',
	'akar-icons',
	'radix-icons',
	'lucide-lab',
	'solar',
	'mingcute',
	'devicon',
	'logos',
]);

const LICENSE_NAMES: Record<string, string> = {
	cc0: 'CC0',
	cc_by: 'CC BY',
	cc_by_sa: 'CC BY-SA',
	mit: 'MIT',
	apache_2: 'Apache 2.0',
	isc: 'ISC',
	ofl: 'OFL',
};

export function licenseName(code: string | undefined): string {
	if (!code) return 'Not stated';
	return LICENSE_NAMES[code] ?? code.replace(/_/g, ' ').toUpperCase();
}

export function packsOf(tags: readonly string[] | undefined): string[] {
	return (tags ?? []).filter((t) => PACK_TAGS.has(t));
}

/** React-friendly attribute names, so the markup pastes into a component. */
export function toJSX(svg: string): string {
	return svg
		.replace(/\bclass=/g, 'className=')
		.replace(/\bstroke-width=/g, 'strokeWidth=')
		.replace(/\bstroke-linecap=/g, 'strokeLinecap=')
		.replace(/\bstroke-linejoin=/g, 'strokeLinejoin=')
		.replace(/\bstroke-dasharray=/g, 'strokeDasharray=')
		.replace(/\bstroke-miterlimit=/g, 'strokeMiterlimit=')
		.replace(/\bfill-rule=/g, 'fillRule=')
		.replace(/\bfill-opacity=/g, 'fillOpacity=')
		.replace(/\bstroke-opacity=/g, 'strokeOpacity=')
		.replace(/\bclip-rule=/g, 'clipRule=')
		.replace(/\bclip-path=/g, 'clipPath=')
		.replace(/\baria-hidden=/g, 'ariaHidden=')
		.replace(/\bxmlns:xlink=/g, 'xmlnsXlink=')
		.replace(/\btext-anchor=/g, 'textAnchor=')
		.replace(/\bfont-family=/g, 'fontFamily=')
		.replace(/\bfont-size=/g, 'fontSize=')
		.replace(/\bfont-weight=/g, 'fontWeight=');
}

/** Collapsed rather than kept: a data URI carries every space it is given. */
export function toDataUri(svg: string): string {
	const compact = svg.replace(/\s+/g, ' ').trim();
	const bytes = new TextEncoder().encode(compact);
	let binary = '';
	for (const b of bytes) binary += String.fromCharCode(b);
	return `data:image/svg+xml;base64,${btoa(binary)}`;
}

/**
 * The download link's href, printed at build time so saving a file works
 * with scripting off. Percent-encoded rather than base64: it is a third
 * smaller for path data and stays readable in the markup.
 */
export function toDownloadHref(svg: string): string {
	return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg.trim())}`;
}
