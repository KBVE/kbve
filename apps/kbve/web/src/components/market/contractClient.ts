import { z } from 'zod';
import { get, post, sessionToken } from '../dashboard/sessionFetch';
import { walletChanged } from './marketClient';
import {
	ContractDetailSchema,
	ContractIdSchema,
	ContractSchema,
	type ContractChangeTermsRequest,
	type ContractEvent,
	type ContractMilestone,
	type ContractProposeRequest,
} from '@kbve/proto/wallet-schema';

// The cancel requests come beside the proto's fields; both must be set before
// an active contract cancels.
export const ContractRowSchema = ContractSchema.extend({
	poster_cancel_requested_at: z.string().optional(),
	taker_cancel_requested_at: z.string().optional(),
});

export type Contract = z.infer<typeof ContractRowSchema>;
export type { ContractEvent, ContractMilestone };
export interface ContractDetail {
	contract: Contract;
	events: ContractEvent[];
}

export type ContractRole = 'poster' | 'taker' | 'arbiter';
export type ContractStatus = 'proposed' | 'active' | 'disputed' | 'completed' | 'cancelled';
export type ProposeBody = Omit<ContractProposeRequest, 'idempotency_key'>;
export type TermsBody = ContractChangeTermsRequest;

export interface ListQuery {
	role?: ContractRole | null;
	status?: ContractStatus | null;
	limit?: number;
	after?: Pick<Contract, 'created_at' | 'contract_id'>;
}

// The wallet writes absent fields as null; the generated schemas read them as missing.
export function dropNulls(v: unknown): unknown {
	if (Array.isArray(v)) return v.map(dropNulls);
	if (v && typeof v === 'object') {
		const out: Record<string, unknown> = {};
		for (const [k, x] of Object.entries(v)) if (x !== null) out[k] = dropNulls(x);
		return out;
	}
	return v;
}

export const parseContract = (r: unknown): Contract => ContractRowSchema.parse(dropNulls(r));

export function parseContracts(r: unknown): Contract[] {
	const rows = Array.isArray(r) ? r : ((r as { contracts?: unknown } | null)?.contracts ?? []);
	return z.array(ContractRowSchema).parse(dropNulls(rows));
}

export function parseDetail(r: unknown): ContractDetail {
	const d = ContractDetailSchema.extend({ contract: ContractRowSchema }).parse(dropNulls(r));
	return { contract: d.contract, events: d.events ?? [] };
}

const contractId = (r: unknown) => ContractIdSchema.parse(r).id;

export interface ContractClient {
	token: () => Promise<string | null>;
	list: (token: string, q: ListQuery) => Promise<Contract[]>;
	detail: (token: string, id: string) => Promise<ContractDetail>;
	/** The wallet does a `key` once, so a retry sends the one it sent before. */
	propose: (token: string, body: ProposeBody, key: string) => Promise<string>;
	changeTerms: (token: string, id: string, body: TermsBody) => Promise<void>;
	accept: (token: string, id: string, termsVersion: number, key: string) => Promise<void>;
	submit: (token: string, id: string, seq: number, note?: string) => Promise<void>;
	release: (token: string, id: string, seq: number, key: string) => Promise<void>;
	dispute: (token: string, id: string, reason: string) => Promise<void>;
	decide: (token: string, id: string, seq: number, toTaker: number, reason: string, key: string) => Promise<void>;
	/** The wallet refuses a decline or cancel once an event follows `lastEvent`. */
	decline: (token: string, id: string, lastEvent?: number, reason?: string) => Promise<void>;
	cancel: (token: string, id: string, lastEvent?: number, reason?: string) => Promise<void>;
	walletChanged: () => void;
}

const BASE = '/api/v1/contracts';
const at = (id: string) => `${BASE}/${encodeURIComponent(id)}`;
const done = () => undefined;

export const contractClient: ContractClient = {
	token: sessionToken,
	list: (token, q) => {
		const p = new URLSearchParams({ limit: String(q.limit ?? 25) });
		if (q.role) p.set('role', q.role);
		if (q.status) p.set('status', q.status);
		if (q.after) {
			p.set('before_created_at', q.after.created_at);
			p.set('before_id', q.after.contract_id);
		}
		return get<unknown>(`${BASE}/me?${p}`, token).then(parseContracts);
	},
	detail: (token, id) => get<unknown>(at(id), token).then(parseDetail),
	propose: (token, body, idempotency_key) => post<unknown>(BASE, token, { ...body, idempotency_key }).then(contractId),
	// kbve-wallet 0.1.15 refuses a body without milestones; an empty list also keeps them.
	changeTerms: (token, id, body) => post<unknown>(`${at(id)}/terms`, token, { ...body, milestones: body.milestones ?? [] }).then(done),
	accept: (token, id, terms_version, idempotency_key) =>
		post<unknown>(`${at(id)}/accept`, token, { terms_version, idempotency_key }).then(done),
	submit: (token, id, seq, note) => post<unknown>(`${at(id)}/milestones/${seq}/submit`, token, { note: note || null }).then(done),
	release: (token, id, seq, idempotency_key) =>
		post<unknown>(`${at(id)}/milestones/${seq}/release`, token, { idempotency_key }).then(done),
	dispute: (token, id, reason) => post<unknown>(`${at(id)}/dispute`, token, { reason }).then(done),
	decide: (token, id, seq, to_taker, reason, idempotency_key) =>
		post<unknown>(`${at(id)}/milestones/${seq}/decide`, token, { to_taker, reason, idempotency_key }).then(done),
	decline: (token, id, last_event_id, reason) => post<unknown>(`${at(id)}/decline`, token, { last_event_id, reason: reason || null }).then(done),
	cancel: (token, id, last_event_id, reason) => post<unknown>(`${at(id)}/cancel`, token, { last_event_id, reason: reason || null }).then(done),
	walletChanged,
};
