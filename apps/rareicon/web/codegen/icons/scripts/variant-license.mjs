/**
 * Per-variant `license` block for IconTerm MDX.
 *
 * The merger moves variants between terms and the site reads a term's
 * default_license for any variant without its own, so a variant that does
 * not carry its licence ends up shown under its host pack's: Game Icons art
 * under a Lucide term read as ISC with no credit. Every generator stamps
 * this block so the licence travels with the SVG.
 */

const LICENSE_URLS = {
	cc0: 'https://creativecommons.org/publicdomain/zero/1.0/',
	mit: 'https://opensource.org/license/mit',
	isc: 'https://opensource.org/license/isc-license-txt',
	apache_2: 'https://www.apache.org/licenses/LICENSE-2.0',
};

// The cc_by enum has no version, and 3.0 and 4.0 oblige different credit, so
// the version is taken from the pack's own attribution line rather than
// guessed.
export function licenseUrl(license, attributionLine) {
	if (license === 'cc_by') {
		const version = attributionLine?.match(/CC BY (\d\.\d)/)?.[1];
		if (!version) {
			throw new Error(`cc_by without a version in "${attributionLine}"`);
		}
		return `https://creativecommons.org/licenses/by/${version}/`;
	}
	const url = LICENSE_URLS[license];
	if (!url) throw new Error(`no licence url for ${license}`);
	return url;
}

export function licenseFieldsYaml(
	{
		license,
		attribution_required,
		attribution_line,
		author,
		author_url,
		source_url,
		commercial_use = true,
		modifications_allowed = true,
	},
	indent,
) {
	const q = JSON.stringify;
	return [
		`license: ${license}`,
		`license_url: ${q(licenseUrl(license, attribution_line))}`,
		`attribution_required: ${attribution_required}`,
		`attribution_line: ${q(attribution_line)}`,
		`author: ${q(author)}`,
		...(author_url ? [`author_url: ${q(author_url)}`] : []),
		`source_url: ${q(source_url)}`,
		`commercial_use: ${commercial_use}`,
		`modifications_allowed: ${modifications_allowed}`,
	]
		.map((line) => `${indent}${line}\n`)
		.join('');
}

export function variantLicenseYaml(info) {
	return `    license:\n${licenseFieldsYaml(info, '      ')}`;
}
