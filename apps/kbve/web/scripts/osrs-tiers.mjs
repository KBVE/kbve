// Counts docs/osrs by content tier and lists the pages the STUB gate drops.
import { readOsrsPages, usedInIndexOf } from '../src/lib/osrs-pages.mjs';
import { NOINDEX_OSRS_STUBS, osrsContentTier } from '../src/lib/osrs-tier.mjs';

const tiers = { STUB: [], BASIC: [], RICH: [] };
const pages = readOsrsPages();
const usedIn = usedInIndexOf(pages);
for (const { path, item } of pages)
	tiers[osrsContentTier(item, usedIn)].push(path);

for (const [tier, paths] of Object.entries(tiers))
	console.log(`${tier}: ${paths.length}`);
console.log(
	`noindex gate is ${NOINDEX_OSRS_STUBS ? 'on' : 'off'}; on, it drops ${tiers.STUB.length} pages:`,
);
for (const path of tiers.STUB) console.log(`  ${path}`);
