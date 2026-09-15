#!/usr/bin/env node
// Generates a site's icon set, OG card and manifest from one brand.json.
//
// Seven of the eight sites shipped without them (see guards:lint-sites): no
// apple-touch-icon, no manifest, and in four cases a <head> pointing at a
// /favicon.svg that was never there. Doing it per site meant seven copies of
// the same sharp pipeline, so the pipeline lives here and each site keeps
// only its palette.
//
//   node tools/web/brand-assets.mjs apps/discordsh/web
//
// Reads <site>/brand.json:
//   { name, short, tagline, accent, bg, text, mark }
// `mark` is optional: a path to an SVG to use as the icon instead of the
// generated monogram, for a site that already has a real one.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import sharp from 'sharp';

const site = process.argv[2];
if (!site) {
	console.error('usage: brand-assets.mjs <site-dir>');
	process.exit(2);
}

const brand = JSON.parse(readFileSync(path.join(site, 'brand.json'), 'utf8'));
const pub = path.join(site, 'public');
const { name, short = name, tagline, accent, bg, text } = brand;

// Monogram: the initials, so a site with no logo still gets a mark that is
// recognisably its own rather than a generic glyph.
const initials = short
	.replace(/\.(sh|com)$/i, '')
	.split(/[\s.-]+/)
	.map((w) => w[0])
	.join('')
	.slice(0, 2)
	.toUpperCase();

// A supplied mark is composed onto the same plate as a monogram rather than
// used as-is: discord.sh's logo is a black path on transparency, which is an
// invisible app icon on a dark home screen.
function plate(inner) {
	return `<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
	<rect width="512" height="512" rx="96" fill="${bg}"/>
	<rect x="16" y="16" width="480" height="480" rx="84" fill="none" stroke="${accent}" stroke-opacity="0.3" stroke-width="10"/>
	${inner}
</svg>`;
}

function markPlate(file) {
	const svg = readFileSync(file, 'utf8');
	const box = svg.match(/viewBox="([\d.\s-]+)"/);
	const [, , w, h] = box ? box[1].trim().split(/\s+/).map(Number) : [0, 0, 24, 24];
	const span = Math.max(w, h);
	const scale = 288 / span;
	// A <style> block in the source beats the inherited fill -- discord.sh's
	// logo carries one that paints the path black, which is what turned the
	// first generated icon into a black star on a black plate.
	const inner = svg
		.replace(/^[\s\S]*?<svg[^>]*>/, '')
		.replace(/<\/svg>\s*$/, '')
		.replace(/<style[\s\S]*?<\/style>/g, '')
		.replace(/\sfill="(?!none)[^"]*"/g, '');

	// Centred, and filled with the accent: the source path carries fill-rule
	// but no fill, so the colour is inherited from this group.
	return plate(
		`<g fill="${accent}" transform="translate(${256 - (w * scale) / 2} ${256 - (h * scale) / 2}) scale(${scale})">${inner}</g>`,
	);
}

const iconSvg =
	brand.mark && existsSync(path.join(site, brand.mark))
		? markPlate(path.join(site, brand.mark))
		: `<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
	<rect width="512" height="512" rx="96" fill="${bg}"/>
	<rect x="16" y="16" width="480" height="480" rx="84" fill="none" stroke="${accent}" stroke-opacity="0.3" stroke-width="10"/>
	<text x="256" y="256" text-anchor="middle" dominant-baseline="central" font-family="Georgia, 'Times New Roman', serif" font-size="${initials.length > 1 ? 210 : 280}" font-weight="700" letter-spacing="4" fill="${accent}">${initials}</text>
</svg>`;

const ogSvg = `<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="630" viewBox="0 0 1200 630">
	<defs>
		<radialGradient id="glow" cx="50%" cy="40%" r="70%">
			<stop offset="0%" stop-color="${accent}" stop-opacity="0.16"/>
			<stop offset="100%" stop-color="${bg}" stop-opacity="0"/>
		</radialGradient>
		<linearGradient id="rule" x1="0" y1="0" x2="1" y2="0">
			<stop offset="0%" stop-color="${accent}" stop-opacity="0"/>
			<stop offset="50%" stop-color="${accent}" stop-opacity="0.9"/>
			<stop offset="100%" stop-color="${accent}" stop-opacity="0"/>
		</linearGradient>
	</defs>
	<rect width="1200" height="630" fill="${bg}"/>
	<rect width="1200" height="630" fill="url(#glow)"/>
	<rect x="28" y="28" width="1144" height="574" rx="18" fill="none" stroke="${accent}" stroke-opacity="0.25" stroke-width="2"/>
	<rect x="516" y="150" width="168" height="168" rx="34" fill="none" stroke="${accent}" stroke-opacity="0.45" stroke-width="4"/>
	<text x="600" y="234" text-anchor="middle" dominant-baseline="central" font-family="Georgia, 'Times New Roman', serif" font-size="${initials.length > 1 ? 82 : 104}" font-weight="700" fill="${accent}">${initials}</text>
	<text x="600" y="408" text-anchor="middle" font-family="Georgia, 'Times New Roman', serif" font-size="86" font-weight="700" letter-spacing="6" fill="${text}">${name}</text>
	<rect x="470" y="446" width="260" height="2" fill="url(#rule)"/>
	<text x="600" y="510" text-anchor="middle" font-family="Georgia, 'Times New Roman', serif" font-size="32" letter-spacing="2" fill="${accent}">${tagline}</text>
</svg>`;

// Never over a site's own: a hand-drawn favicon.svg is the one brand asset
// some of these sites already had.
const faviconPath = path.join(pub, 'favicon.svg');
if (existsSync(faviconPath)) {
	console.log('  favicon.svg exists, left alone');
} else {
	writeFileSync(faviconPath, iconSvg, 'utf8');
	console.log('  favicon.svg');
}

for (const [file, size] of [
	['apple-touch-icon.png', 180],
	['icon-192.png', 192],
	['icon-512.png', 512],
]) {
	const info = await sharp(Buffer.from(iconSvg), { density: 384 })
		.resize(size, size)
		.png({ compressionLevel: 9 })
		.toFile(path.join(pub, file));
	console.log(`  ${file} ${info.width}x${info.height} ${info.size}b`);
}

const og = await sharp(Buffer.from(ogSvg), { density: 144 })
	.resize(1200, 630)
	.png({ compressionLevel: 9 })
	.toFile(path.join(pub, 'og.png'));
console.log(`  og.png ${og.width}x${og.height} ${og.size}b`);

writeFileSync(
	path.join(pub, 'site.webmanifest'),
	`${JSON.stringify(
		{
			name,
			short_name: short,
			description: tagline,
			start_url: '/',
			scope: '/',
			display: 'standalone',
			background_color: bg,
			theme_color: bg,
			icons: [
				{ src: '/icon-192.png', sizes: '192x192', type: 'image/png' },
				{ src: '/icon-512.png', sizes: '512x512', type: 'image/png' },
				{
					src: '/icon-512.png',
					sizes: '512x512',
					type: 'image/png',
					purpose: 'maskable',
				},
			],
		},
		null,
		'\t',
	)}\n`,
	'utf8',
);
console.log(`  site.webmanifest`);
