import type {
	ApplicationStatusValue,
	BudgetTypeValue,
	EngagementStatusValue,
	GigStatusValue,
} from '@kbve/proto/jobboard-schema';
export {
	Capability,
	ApplicationStatus,
	BudgetType as BudgetTypeEnum,
	GigStatus as GigStatusEnum,
} from '@kbve/proto/jobboard-schema';
export type { CapabilityValue } from '@kbve/proto/jobboard-schema';

export interface Vertical {
	id: number;
	slug: string;
	label: string;
	description: string;
	status: number;
	sort_order: number;
}

export type TaxonomyKind = 1 | 2 | 3;

export interface TaxonomyItem {
	id: number;
	vertical_id: number;
	kind: TaxonomyKind;
	name: string;
	label: string;
	status: number;
}

export type BudgetType = BudgetTypeValue;
export type GigStatus = GigStatusValue;
export type LocationPref = 0 | 1 | 2;

export interface PosterRef {
	handle: string;
	display_name: string;
	org_name: string;
	avatar_url: string;
}

export interface Gig {
	id: string;
	slug?: string;
	vertical_id: number;
	vertical_slug: string;
	title: string;
	summary: string;
	description: string;
	budget_type: BudgetType;
	budget_min: number;
	budget_max: number;
	currency: string;
	deadline: string | null;
	location_pref: LocationPref;
	status: GigStatus;
	published_at: string | null;
	created_at: string;
	poster: PosterRef | null;
	disciplines: TaxonomyItem[];
	tools: TaxonomyItem[];
	skills: TaxonomyItem[];
	applicant_count: number;
}

export type Availability = 0 | 1 | 2;

export type MediaKind = 'image' | 'video' | 'youtube' | 'itch' | 'audio';

export interface Media {
	kind: MediaKind;
	url: string;
	caption: string;
	poster_url?: string;
}

export interface PortfolioItem {
	id: string;
	title: string;
	description: string;
	source: string;
	media: Media[];
	tags: TaxonomyItem[];
}

export type RankTier =
	| 'recruit'
	| 'adventurer'
	| 'artisan'
	| 'veteran'
	| 'master'
	| 'legend';

export interface Rank {
	tier: RankTier;
	label: string;
	min_reputation: number;
}

export interface Badge {
	id: string;
	label: string;
	icon: string;
	description: string;
}

export interface TalentProfile {
	user_id: string;
	handle: string;
	display_name: string;
	avatar_url: string;
	headline: string;
	location: string;
	years_experience: number;
	availability: Availability;
	rate_min: number;
	rate_max: number;
	currency: string;
	bio?: string;
	vertical_slugs: string[];
	disciplines: TaxonomyItem[];
	tools: TaxonomyItem[];
	skills: TaxonomyItem[];
	reputation: number;
	rank: RankTier;
	badges: Badge[];
	rating_avg: number;
	rating_count: number;
	portfolio: PortfolioItem[];
}

export interface GigQuery {
	q?: string;
	discipline?: string;
	tool?: string;
	skill?: string;
	location_pref?: LocationPref;
	budget_min?: number;
	cursor?: string;
}

export interface GigList {
	gigs: Gig[];
	next_cursor: string | null;
}

export interface TalentQuery {
	q?: string;
	discipline?: string;
	tool?: string;
	availability?: Availability;
	cursor?: string;
}

export interface TalentList {
	talent: TalentProfile[];
	next_cursor: string | null;
}

export interface TaxonomyResponse {
	vertical_id: number;
	taxonomy: TaxonomyItem[];
}

export interface CreateGigInput {
	title: string;
	summary: string;
	description: string;
	budget_type: BudgetType;
	budget_min: number;
	budget_max: number;
	currency: string;
	location_pref: LocationPref;
	deadline: string | null;
	tag_ids: number[];
}

export interface ApplyInput {
	cover_message: string;
	proposed_rate: number;
	proposed_rate_type: BudgetType;
	portfolio_item_ids: string[];
}

export interface Engagement {
	id: string;
	status: EngagementStatusValue;
	contract_id: string | null;
	arbiter_id: string | null;
	agreed_rate: number | null;
}

export interface GigApplication {
	id: string;
	gig_id: string;
	gig_title: string;
	gig_status: GigStatus;
	currency: string;
	cover_message: string;
	proposed_rate: number;
	proposed_rate_type: BudgetType;
	status: ApplicationStatusValue;
	created_at: string;
	applicant: { handle: string; headline: string } | null;
	portfolio_items: { id: string; title: string }[];
	engagement: Engagement | null;
}

export interface GigApplicationList {
	applications: GigApplication[];
	next_cursor: string | null;
}

export interface AcceptInput {
	arbiter_id: string;
	agreed_rate?: number;
}

export type Capabilities = number;
export type ApplicationStatusCode = 0 | 1 | 2;

export type LinkKind =
	| 'github'
	| 'linkedin'
	| 'website'
	| 'x'
	| 'itch'
	| 'artstation'
	| 'other';

export type {
	ProfileLink,
	ProfileDraft,
	SubmitApplicationInput,
	MembershipApplication,
	AdminApplication,
	DecisionInput,
} from '@kbve/proto/jobboard-schema';
export {
	ProfileLinkSchema,
	ProfileDraftSchema,
	SubmitApplicationInputSchema,
	MembershipApplicationSchema,
	AdminApplicationSchema,
	DecisionInputSchema,
} from '@kbve/proto/jobboard-schema';
