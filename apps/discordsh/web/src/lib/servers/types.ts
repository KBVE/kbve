// ── Static category definitions ─────────────────────────────────────

export interface Category {
	id: string;
	label: string;
	icon: string;
	color: string;
}

export const CATEGORIES: Category[] = [
	{ id: 'gaming', label: 'Gaming', icon: 'gamepad-2', color: 'violet' },
	{ id: 'anime', label: 'Anime & Manga', icon: 'tv', color: 'pink' },
	{ id: 'music', label: 'Music', icon: 'music', color: 'blue' },
	{ id: 'tech', label: 'Technology', icon: 'cpu', color: 'cyan' },
	{ id: 'art', label: 'Art & Creative', icon: 'palette', color: 'amber' },
	{
		id: 'education',
		label: 'Education',
		icon: 'graduation-cap',
		color: 'green',
	},
	{ id: 'social', label: 'Social', icon: 'users', color: 'indigo' },
	{
		id: 'programming',
		label: 'Programming',
		icon: 'code',
		color: 'emerald',
	},
	{ id: 'memes', label: 'Memes & Humor', icon: 'smile', color: 'yellow' },
	{
		id: 'crypto',
		label: 'Crypto & Finance',
		icon: 'coins',
		color: 'orange',
	},
	{ id: 'roleplay', label: 'Roleplay', icon: 'swords', color: 'red' },
	{ id: 'nsfw', label: 'NSFW', icon: 'shield-alert', color: 'rose' },
];

export const CATEGORY_MAP = new Map(CATEGORIES.map((c) => [c.id, c]));

// ── Server card data ────────────────────────────────────────────────

export interface ServerCard {
	server_id: string;
	name: string;
	summary: string;
	icon_url: string | null;
	banner_url: string | null;
	invite_code: string;
	categories: string[];
	member_count: number;
	vote_count: number;
	/** Votes this UTC month; absent until the listings migration runs. */
	month_votes?: number | null;
	slug?: string | null;
	is_online: boolean;
	kind?: ListingKind;
	language?: string | null;
	presence_count?: number | null;
	server_count?: number | null;
	featured?: boolean;
	verified?: boolean;
	tags?: string[];
}

export type ListingKind = 'server' | 'bot';

/** A row of GET /listings, before its categories are named. */
export interface ListingRow {
	listing_id: string;
	kind: ListingKind;
	slug: string | null;
	name: string;
	summary: string;
	icon_url: string | null;
	banner_url: string | null;
	categories: number[];
	tags: string[];
	language: string | null;
	vote_count: number;
	month_votes: number;
	featured: boolean;
	verified: boolean;
	created_at: string;
	bumped_at: string | null;
	invite_code: string | null;
	member_count: number | null;
	presence_count: number | null;
	server_count: number | null;
}

/** GET /listings/{key}: one listing with what the viewer has done to it. */
export interface ListingDetail extends ListingRow {
	description: string | null;
	status: number;
	updated_at: string | null;
	invite_dead: boolean;
	invite_permissions: number | null;
	prefix: string | null;
	support_invite: string | null;
	website_url: string | null;
	source_url: string | null;
	rating_avg: number | null;
	rating_count: number;
	is_owner: boolean;
	is_staff: boolean;
	favorited: boolean;
	reminded: boolean;
	my_rating: number | null;
	my_vote_at: string | null;
}

export interface Review {
	review_id: string;
	username: string | null;
	rating: number;
	body: string | null;
	reply: string | null;
	created_at: string;
	updated_at: string | null;
	reply_at: string | null;
}

export interface TagCount {
	tag: string;
	uses: number;
}

// The database numbers report reasons 1-6 in this order.
export const REPORT_REASONS = [
	'Spam or fake',
	'Adult content not marked NSFW',
	'Harassment or hate',
	'Scam or phishing',
	'Dead invite',
	'Other',
] as const;

export const LANGUAGES: { code: string; label: string }[] = [
	{ code: 'en', label: 'English' },
	{ code: 'es', label: 'Español' },
	{ code: 'pt', label: 'Português' },
	{ code: 'fr', label: 'Français' },
	{ code: 'de', label: 'Deutsch' },
	{ code: 'it', label: 'Italiano' },
	{ code: 'nl', label: 'Nederlands' },
	{ code: 'pl', label: 'Polski' },
	{ code: 'ru', label: 'Русский' },
	{ code: 'uk', label: 'Українська' },
	{ code: 'tr', label: 'Türkçe' },
	{ code: 'ar', label: 'العربية' },
	{ code: 'hi', label: 'हिन्दी' },
	{ code: 'id', label: 'Bahasa Indonesia' },
	{ code: 'vi', label: 'Tiếng Việt' },
	{ code: 'th', label: 'ไทย' },
	{ code: 'ja', label: '日本語' },
	{ code: 'ko', label: '한국어' },
	{ code: 'zh', label: '中文' },
];

// ── Sort options ────────────────────────────────────────────────────

export type SortOption =
	'votes' | 'top' | 'members' | 'online' | 'newest' | 'bumped' | 'relevance';
