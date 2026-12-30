// Everything structured data may claim about the game, in one place. Each line
// is checked against design.md § "Facts the site may state": a search engine
// shows these as fact, so nothing here is a rating, a price, a date or a count
// the game does not ship.

export const SITE = 'https://rareicon.com';

export const STEAM_APP = 'https://store.steampowered.com/app/2238370/RareIcon/';
export const STEAM_DEMO = 'https://store.steampowered.com/app/3791950/';

export const ORG_ID = `${SITE}/#kbve`;
export const SITE_ID = `${SITE}/#website`;
export const GAME_ID = `${SITE}/#game`;

export interface SeoImage {
	src: string;
	width?: number;
	height?: number;
	alt: string;
}

export const KEY_ART: SeoImage = {
	src: `${SITE}/assets/steam/rareicon_library_header_920_x_430px.png`,
	width: 920,
	height: 430,
	alt: 'RareIcon key art: the wordmark over a pixel-art forest and autumn village',
};

/** The 1200 x 630 link card (public/og.png): a 1:1 frame of the browser build beside the tagline. */
export const SOCIAL_CARD: SeoImage = {
	src: `${SITE}/og.png`,
	width: 1200,
	height: 630,
	alt: 'RareIcon: a world that keeps its own hours. A stone house in Rareford with a goblin band on the green.',
};

function screen(file: string, alt: string): SeoImage {
	return { src: `${SITE}/assets/screens/${file}`, width: 1200, height: 900, alt };
}

export const SCREENS = {
	gate: screen(
		'rareford-gate.png',
		'A stone house open to view in Rareford, a goblin band on the green',
	),
	portal: screen(
		'rareford-portal.png',
		'The player and two companions standing on the green beside a stone portal and a hand cart',
	),
	slime: screen(
		'demonic-slime.png',
		'A fight under an oak: the party strikes a Demonic Slime, its health card open above it',
	),
	shop: screen(
		'the-shop.png',
		'A shop seen from above with its front wall open: a counter, shelves of books and a staircase',
	),
} as const;

// The capture that shows what a page is about, so a shared link previews that
// rather than the same key art as every other page on the site.
export const PAGE_IMAGES: Record<string, SeoImage> = {
	'game/overview': SCREENS.portal,
	'game/world': SCREENS.gate,
	'game/factions': SCREENS.gate,
	'game/loop': SCREENS.shop,
	'game/combat': SCREENS.slime,
	'game/units': SCREENS.slime,
	'guides/introduction': SCREENS.portal,
};

export const ORG = {
	'@type': 'Organization',
	'@id': ORG_ID,
	name: 'KBVE',
	url: 'https://kbve.com',
	sameAs: ['https://github.com/KBVE/kbve', 'https://kbve.com/discord/'],
};

export const WEBSITE = {
	'@type': 'WebSite',
	'@id': SITE_ID,
	name: 'RareIcon',
	url: `${SITE}/`,
	inLanguage: 'en',
	publisher: { '@id': ORG_ID },
};

// No SearchAction: search is Pagefind, which only runs in the browser, so no
// URL template returns results to a crawler that follows it.

export function videoGame(description: string | undefined) {
	return {
		'@type': 'VideoGame',
		'@id': GAME_ID,
		name: 'RareIcon',
		url: `${SITE}/`,
		description,
		image: KEY_ART.src,
		screenshot: Object.values(SCREENS).map((s) => s.src),
		genre: ['Role-playing', 'Fantasy'],
		playMode: ['SinglePlayer', 'MultiPlayer'],
		gamePlatform: ['Web browser', 'Windows', 'Linux', 'macOS'],
		operatingSystem: 'Windows, Linux, macOS (Apple silicon)',
		applicationCategory: 'Game',
		inLanguage: 'en',
		author: { '@id': ORG_ID },
		publisher: { '@id': ORG_ID },
		sameAs: [STEAM_APP, STEAM_DEMO],
	};
}
