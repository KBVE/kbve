// The site's one way to the Axum API.

import { z } from 'zod';
import {
	AdminApplicationSchema,
	MembershipApplicationSchema,
} from '@kbve/proto/jobboard-schema';
import type {
	AcceptInput,
	ApplyInput,
	CreateGigInput,
	DecisionInput,
	Gig,
	GigApplication,
	GigApplicationList,
	GigList,
	GigQuery,
	SubmitApplicationInput,
	TalentList,
	TalentProfile,
	TalentQuery,
	TaxonomyResponse,
	Vertical,
} from './types';

export * from './types';

export const API_BASE = '/api';

export class ApiError extends Error {
	constructor(
		public status: number,
		message: string,
	) {
		super(message);
	}
}

/** The API answered that there is no such thing; an id it cannot read is a 400. */
export const isMissing = (error: unknown): boolean =>
	error instanceof ApiError && (error.status === 404 || error.status === 400);

// Supabase access token, registered once by <AuthBridge/> (main.tsx). Attached
// as a bearer on every API call when signed in; authed routes (/applications,
// /admin/*) require it, public routes ignore it.
let tokenGetter: (() => Promise<string | null>) | null = null;
export function setAuthTokenGetter(fn: () => Promise<string | null>): void {
	tokenGetter = fn;
}

const REQUEST_TIMEOUT_MS = 15_000;

function errorMessage(status: number, text: string): string {
	try {
		const body = JSON.parse(text) as {
			errorMessage?: string;
			message?: string;
			error?: string;
		};
		if (body?.errorMessage) return body.errorMessage;
		if (body?.message) return body.message;
		if (body?.error) return body.error;
	} catch {
		if (text) return text.slice(0, 300);
	}
	return `HTTP ${status}`;
}

export async function api<T>(path: string, init?: RequestInit): Promise<T> {
	const token = tokenGetter ? await tokenGetter() : null;
	let res: Response;
	try {
		res = await fetch(`${API_BASE}${path}`, {
			...init,
			headers: {
				'content-type': 'application/json',
				...(token ? { authorization: `Bearer ${token}` } : {}),
				...(init?.headers as Record<string, string> | undefined),
			},
			signal: init?.signal ?? AbortSignal.timeout(REQUEST_TIMEOUT_MS),
		});
	} catch (err) {
		throw new ApiError(
			0,
			err instanceof Error ? err.message : 'Request failed',
		);
	}
	const text = await res.text();
	if (!res.ok) throw new ApiError(res.status, errorMessage(res.status, text));
	if (!text) return null as T;
	try {
		return JSON.parse(text) as T;
	} catch {
		return null as T;
	}
}

/** Validate a fetched payload against a generated zod schema before it reaches a
 * component. A backend contract drift (renamed/missing field, wrong shape) is
 * surfaced here as a typed ApiError instead of an undefined deref deep in the
 * tree. Reusable across verticals as their handlers land. */
export function parseJson<T>(
	schema: z.ZodType<T>,
	data: unknown,
	where: string,
): T {
	const result = schema.safeParse(data);
	if (!result.success) {
		throw new ApiError(
			0,
			`${where}: response failed schema validation — ${result.error.message}`,
		);
	}
	return result.data;
}

export interface Meta {
	version: string;
	dev: boolean;
}

/** Server runtime metadata (public). `dev` drives the dev-mode banner. */
export function fetchMeta(): Promise<Meta> {
	return api<Meta>('/meta');
}

const qs = <T extends object>(params: T): string => {
	const sp = new URLSearchParams();
	for (const [k, v] of Object.entries(params)) {
		if (v !== undefined && v !== null && v !== '') sp.set(k, String(v));
	}
	const s = sp.toString();
	return s ? `?${s}` : '';
};

// ── Query surface ──────────────────────────────────────────────────────

export function fetchVerticals(): Promise<{ verticals: Vertical[] }> {
	return api('/verticals');
}

export function fetchTaxonomy(verticalId: number): Promise<TaxonomyResponse> {
	return api(`/verticals/${verticalId}/taxonomy`);
}

export function fetchGigs(query: GigQuery = {}): Promise<GigList> {
	return api(`/gigs${qs(query)}`);
}

export function fetchGig(id: string): Promise<Gig> {
	return api(`/gigs/${encodeURIComponent(id)}`);
}

export function fetchTalent(query: TalentQuery = {}): Promise<TalentList> {
	return api(`/talent${qs(query)}`);
}

export function fetchTalentByHandle(handle: string): Promise<TalentProfile> {
	return api(`/talent/${encodeURIComponent(handle)}`);
}

export function createGig(input: CreateGigInput): Promise<Gig> {
	return api('/gigs', { method: 'POST', body: JSON.stringify(input) });
}

/** The caller's own gigs, in every state. */
export function fetchMyGigs(cursor?: string): Promise<GigList> {
	return api(`/me/gigs${qs({ cursor })}`);
}

export function fetchMyPortfolio(): Promise<{
	portfolio: { id: string; title: string }[];
}> {
	return api('/me/portfolio');
}

/** The caller's own applications, or the one to `gigId`. */
export function fetchMyGigApplications(
	query: { gig_id?: string; cursor?: string } = {},
): Promise<GigApplicationList> {
	return api(`/me/gig-applications${qs(query)}`);
}

/** Who applied to a gig, for its poster. */
export function fetchGigApplications(
	gigId: string,
	cursor?: string,
): Promise<GigApplicationList> {
	return api(`/gigs/${gigId}/applications${qs({ cursor })}`);
}

export function moveGigApplication(
	id: string,
	move: 'withdraw' | 'shortlist' | 'decline',
): Promise<GigApplication> {
	return api(`/gig-applications/${id}/${move}`, { method: 'POST' });
}

export function acceptGigApplication(
	id: string,
	input: AcceptInput,
): Promise<GigApplication> {
	return api(`/gig-applications/${id}/accept`, {
				method: 'POST',
				body: JSON.stringify(input),
			});
}

export function applyToGig(
	gigId: string,
	input: ApplyInput,
): Promise<GigApplication> {
	return api(`/gigs/${gigId}/applications`, {
				method: 'POST',
				body: JSON.stringify(input),
			});
}

// ── Identity (always live — real endpoint, auth required) ──

export interface AuthMe {
	user_id: string;
	username: string | null;
	role: string;
	talent_profile: boolean;
	client_profile: boolean;
}

export function fetchAuthMe(): Promise<AuthMe> {
	return api('/auth/me');
}

// ── Membership / vetting (always live — real endpoints, auth required) ──
//
// Responses are runtime-validated against the proto-generated zod schemas so a
// backend contract drift fails loudly at the boundary. The submit/decision
// acknowledgements have no generated message, so their tiny shapes are declared
// inline.

const SubmitResultSchema = z.object({
	id: z.string(),
	status: z.number(),
	created_at: z.string(),
});

const DecisionResultSchema = z.object({
	success: z.boolean(),
	id: z.string(),
	status: z.number(),
});

const MyApplicationSchema = z.object({
	application: MembershipApplicationSchema.nullable(),
});

const AdminApplicationsSchema = z.object({
	applications: z.array(AdminApplicationSchema),
});

export async function submitApplication(
	input: SubmitApplicationInput,
): Promise<z.infer<typeof SubmitResultSchema>> {
	const data = await api<unknown>('/applications', {
		method: 'POST',
		body: JSON.stringify(input),
	});
	return parseJson(SubmitResultSchema, data, 'POST /applications');
}

export async function fetchMyApplication(): Promise<
	z.infer<typeof MyApplicationSchema>
> {
	const data = await api<unknown>('/applications');
	return parseJson(MyApplicationSchema, data, 'GET /applications');
}

export async function fetchAdminApplications(): Promise<
	z.infer<typeof AdminApplicationsSchema>
> {
	const data = await api<unknown>('/admin/applications');
	return parseJson(AdminApplicationsSchema, data, 'GET /admin/applications');
}

export async function decideApplication(
	id: string,
	input: DecisionInput,
): Promise<z.infer<typeof DecisionResultSchema>> {
	const data = await api<unknown>(`/admin/applications/${id}/decision`, {
		method: 'POST',
		body: JSON.stringify(input),
	});
	return parseJson(
		DecisionResultSchema,
		data,
		'POST /admin/applications/:id/decision',
	);
}
