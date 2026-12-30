import { esc } from '../dashboard/html';
import type {
	Contract,
	ContractEvent,
	ContractMilestone,
	ContractRole,
	ContractStatus,
	ProposeBody,
	TermsBody,
} from './contractClient';
import { RequestError } from '../dashboard/sessionFetch';
import { formatKhash, formatRelative, wholeAmount } from './format';
import { outcomeUnknown } from './sendOnce';

export const CREDITS_PER_DOLLAR = 1_000_000;
/** The wallet's cap: the arbiter fee is at most a tenth of the total. */
export const FEE_CAP_DIVISOR = 10;
/** The wallet's cap. */
export const MAX_MILESTONES = 100;
// wallet.contract_staff_can: USER_MANAGE or superadmin decides; USER_VIEW only reads.
const STAFF_DECIDES = 0x800 | 0x40000000;

type Tone = 'ok' | 'warn' | 'crit' | 'info';

export const contractHref = (id: string) => `/market/contracts/view/?id=${encodeURIComponent(id)}`;
export const CONTRACTS_HREF = '/market/contracts/';
export const PROPOSE_HREF = '/market/contracts/new/';

export function dollars(credits: number): string {
	const d = credits / CREDITS_PER_DOLLAR;
	const exact = credits % (CREDITS_PER_DOLLAR / 100) === 0;
	return `$${d.toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: exact ? 2 : 6 })}`;
}

export function formatAmount(n: number | null | undefined, currency: string): string {
	if (n === null || n === undefined) return '—';
	if (currency === 'khash') return formatKhash(n);
	return `${n.toLocaleString('en-US')} credits (${dollars(n)})`;
}

const STATUS: Record<string, [string, Tone]> = {
	proposed: ['Proposed', 'warn'],
	active: ['Active', 'ok'],
	disputed: ['Disputed', 'crit'],
	completed: ['Completed', 'info'],
	cancelled: ['Cancelled', 'crit'],
};

const MILESTONE: Record<string, [string, Tone]> = {
	open: ['Open', 'info'],
	submitted: ['Submitted', 'warn'],
	released: ['Released', 'ok'],
	refunded: ['Refunded', 'crit'],
	split: ['Split', 'info'],
};

const EVENT: Record<string, string> = {
	proposed: 'proposed the contract',
	terms_changed: 'changed the terms',
	accepted: 'accepted the terms',
	activated: 'activated it; the total went into escrow',
	milestone_submitted: 'submitted a milestone',
	milestone_released: 'released a milestone',
	dispute_opened: 'opened a dispute',
	milestone_decided: 'decided a milestone',
	arbiter_declined: 'declined to arbitrate',
	escalated: 'sent the dispute to staff',
	cancel_requested: 'asked to cancel',
	cancelled: 'cancelled the contract',
	completed: 'completed the contract',
};

export const ROLES: readonly ContractRole[] = ['poster', 'taker', 'arbiter'];
export const STATUSES: readonly ContractStatus[] = ['proposed', 'active', 'disputed', 'completed', 'cancelled'];
const ROLE_LABEL: Record<string, string> = { poster: 'Poster', taker: 'Taker', arbiter: 'Arbiter', staff: 'Staff' };

export const contractStatus = (s: string): [string, Tone] => STATUS[s] ?? [s, 'info'];
export const milestoneStatus = (s: string): [string, Tone] => MILESTONE[s] ?? [s, 'info'];
export const roleLabel = (r: string) => ROLE_LABEL[r] ?? r;
const pill = ([label, tone]: [string, Tone]) => `<span class="bd-pill" data-tone="${tone}">${esc(label)}</span>`;

const time = (iso: string | null | undefined) => {
	const t = iso ? Date.parse(iso) : NaN;
	return Number.isFinite(t) ? t : 0;
};

export function readContractId(search: string): string | null {
	const raw = new URLSearchParams(search).get('id')?.trim() ?? '';
	return /^[0-9a-f-]{32,36}$/i.test(raw) ? raw : null;
}

export function roleOf(c: Contract, me: string | null): ContractRole | null {
	if (!me) return null;
	if (c.poster_id === me) return 'poster';
	if (c.taker_id === me) return 'taker';
	if (c.arbiter_id === me) return 'arbiter';
	return null;
}

const acceptedAt = (c: Contract, r: ContractRole) =>
	r === 'poster' ? c.poster_accepted_at : r === 'taker' ? c.taker_accepted_at : c.arbiter_accepted_at;
const cancelAskedAt = (c: Contract, r: ContractRole) =>
	r === 'poster' ? c.poster_cancel_requested_at : r === 'taker' ? c.taker_cancel_requested_at : undefined;

/** The one party that asked to cancel an active contract. */
export const cancelAsker = (c: Contract) => (['poster', 'taker'] as const).find((r) => cancelAskedAt(c, r));

export const unsettled = (m: ContractMilestone) => m.status === 'open' || m.status === 'submitted';
const milestones = (c: Contract) => [...(c.milestones ?? [])].sort((a, b) => a.seq - b.seq);

export interface Actions {
	/** null for a viewer who is not a party: only staff can read such a contract. */
	role: ContractRole | null;
	staff: boolean;
	accept: boolean;
	changeTerms: boolean;
	submit: number[];
	release: number[];
	dispute: boolean;
	decide: number[];
	decline: boolean;
	cancel: boolean;
	/** This party asked to cancel; the other has not yet. */
	cancelAsked: boolean;
}

const NONE: Omit<Actions, 'role' | 'staff'> = {
	accept: false,
	changeTerms: false,
	submit: [],
	release: [],
	dispute: false,
	decide: [],
	decline: false,
	cancel: false,
	cancelAsked: false,
};

/** What this viewer may do; the wallet's functions are the authority, this only hides what they would refuse. */
export function actions(c: Contract, me: string | null, now: number, staffPerms = 0): Actions {
	if (!me) return { role: null, staff: false, ...NONE };
	const role = roleOf(c, me);
	const staff = role === null;
	const party = role === 'poster' || role === 'taker';
	const ms = milestones(c);
	const out: Actions = { role, staff, ...NONE };
	const seqs = (f: (m: ContractMilestone) => boolean) => ms.filter(f).map((m) => m.seq);

	switch (c.status) {
		case 'proposed': {
			const expired = c.deadline !== undefined && time(c.deadline) <= now;
			out.accept = role !== null && !acceptedAt(c, role) && !expired;
			out.changeTerms = party;
			out.decline = role === 'arbiter';
			out.cancel = party;
			break;
		}
		case 'active': {
			if (role === 'taker') out.submit = seqs((m) => m.status === 'open');
			if (role === 'poster') out.release = seqs((m) => m.status === 'submitted');
			out.dispute = party;
			out.cancelAsked = party && Boolean(cancelAskedAt(c, role));
			out.cancel = party && !out.cancelAsked;
			break;
		}
		case 'disputed': {
			if (role === 'poster') out.release = seqs((m) => m.status === 'submitted');
			const due = c.escalated || (c.dispute_deadline !== undefined && time(c.dispute_deadline) <= now);
			if ((role === 'arbiter' && !due) || (staff && due && (staffPerms & STAFF_DECIDES) !== 0)) out.decide = seqs(unsettled);
			out.decline = role === 'arbiter' && !c.escalated;
			break;
		}
	}
	return out;
}

export function anyAction(a: Actions): boolean {
	return a.accept || a.changeTerms || a.dispute || a.decline || a.cancel || a.submit.length + a.release.length + a.decide.length > 0;
}

/** One line on what the contract waits for, from this viewer's side. */
export function nextStep(c: Contract, a: Actions, now: number): string {
	const ms = milestones(c);
	switch (c.status) {
		case 'proposed': {
			if (!c.arbiter_id) return 'The arbiter stepped down; a party names a new one by changing the terms.';
			const waiting = ROLES.filter((r) => !acceptedAt(c, r)).map((r) => roleLabel(r).toLowerCase());
			if (a.accept) return `Waiting on you${waiting.length > 1 ? ` and the ${waiting.filter((w) => w !== a.role).join(' and ')}` : ''} to accept version ${c.terms_version}.`;
			return waiting.length ? `Waiting on the ${waiting.join(' and ')} to accept version ${c.terms_version}.` : 'Every party accepted; activating.';
		}
		case 'active': {
			if (a.cancelAsked) return 'You asked to cancel; it cancels once the other party asks too.';
			const asker = cancelAsker(c);
			if (asker) return `The ${asker} asked to cancel; it cancels once ${a.cancel ? 'you ask' : `the ${asker === 'poster' ? 'taker' : 'poster'} asks`} too.`;
			const submitted = ms.filter((m) => m.status === 'submitted').length;
			const open = ms.filter((m) => m.status === 'open').length;
			if (submitted) return `${submitted} milestone${submitted > 1 ? 's' : ''} submitted, waiting on the poster to release.`;
			return `${open} milestone${open === 1 ? '' : 's'} open, waiting on the taker.`;
		}
		case 'disputed': {
			if (c.escalated) return 'The dispute is with KBVE staff.';
			const due = c.dispute_deadline ? time(c.dispute_deadline) : 0;
			if (due && due <= now) return 'The arbiter missed the deadline; staff decide next.';
			return `In dispute. The arbiter decides${due ? ` by ${new Date(due).toLocaleString()}` : ''}, or staff do after.`;
		}
		case 'completed':
			return 'Every milestone is settled.';
		case 'cancelled':
			return 'Cancelled. Anything unsettled went back to the poster.';
	}
	return '';
}

export function title(c: Contract): string {
	const ms = milestones(c);
	if (!ms.length) return 'Contract';
	return ms.length > 1 ? `${ms[0].title} and ${ms.length - 1} more` : ms[0].title;
}

const short = (id: string | undefined) => (id ? id.slice(0, 8) : 'none');

export function heroHtml(c: Contract, a: Actions): string {
	const who = a.role ? `You are the ${roleLabel(a.role).toLowerCase()}.` : a.staff ? 'You are reading this as staff.' : '';
	return `<h1 class="bento-title ct-title" id="ct-title"><span title="${esc(title(c))}">${esc(title(c))}</span></h1><p class="mkt-item__meta">Contract <code>${esc(c.contract_id)}</code>, terms version ${c.terms_version}, proposed ${esc(formatRelative(c.created_at))}</p><div class="mkt-item__tags">${pill(contractStatus(c.status))}${c.escalated ? pill(['With staff', 'crit']) : ''}</div><p class="mkt-item__who">${esc(who)}</p>`;
}

export interface Party {
	role: ContractRole;
	id: string | undefined;
	you: boolean;
	acceptedAt: string | undefined;
	/** The newest version this party accepted, from the event log. */
	lastVersion: number | null;
}

export function parties(c: Contract, events: readonly ContractEvent[], me: string | null): Party[] {
	return ROLES.map((role) => {
		const id = role === 'poster' ? c.poster_id : role === 'taker' ? c.taker_id : c.arbiter_id;
		const versions = events.filter((e) => (e.kind === 'accepted' || e.kind === 'proposed') && e.actor_role === role).map((e) => e.terms_version);
		return {
			role,
			id,
			you: Boolean(me && id === me),
			acceptedAt: acceptedAt(c, role),
			lastVersion: versions.length ? Math.max(...versions) : null,
		};
	});
}

export function acceptanceText(p: Party, c: Contract): string {
	if (!p.id) return 'Not named';
	if (p.acceptedAt) return `Accepted version ${c.terms_version} ${formatRelative(p.acceptedAt)}`;
	if (p.lastVersion !== null) return `Accepted version ${p.lastVersion}; version ${c.terms_version} waits`;
	return c.status === 'proposed' ? `Version ${c.terms_version} waits` : 'Did not accept';
}

export function partyHtml(p: Party, c: Contract): string {
	const tone: Tone = p.acceptedAt ? 'ok' : c.status === 'proposed' ? 'warn' : 'info';
	return `<div class="ct-party__role">${esc(roleLabel(p.role))}${p.you ? ' <span class="ct-you">you</span>' : ''}</div><code class="ct-party__id" title="${esc(p.id ?? '')}">${esc(p.id ?? 'none')}</code><span class="bd-pill" data-tone="${tone}">${esc(acceptanceText(p, c))}</span>`;
}

function milestoneSettled(m: ContractMilestone, currency: string): string {
	if (m.status === 'split') return `${formatAmount(m.to_taker ?? 0, currency)} to the taker, ${formatAmount(m.to_poster ?? 0, currency)} back`;
	if (m.status === 'released') return m.settled_at ? `Released ${formatRelative(m.settled_at)}` : 'Released';
	if (m.status === 'refunded') return m.settled_at ? `Refunded ${formatRelative(m.settled_at)}` : 'Refunded';
	if (m.status === 'submitted') return m.submitted_at ? `Submitted ${formatRelative(m.submitted_at)}` : 'Submitted';
	return '';
}

export function milestoneRowHtml(m: ContractMilestone, currency: string, a: Actions): string {
	const btns = [
		a.submit.includes(m.seq) ? `<button type="button" class="bd-btn" data-ct-submit="${m.seq}">Submit</button>` : '',
		a.release.includes(m.seq) ? `<button type="button" class="bento-btn bento-btn--primary" data-ct-release="${m.seq}">Release</button>` : '',
		a.decide.includes(m.seq) ? `<button type="button" class="bd-btn" data-ct-decide="${m.seq}">Decide</button>` : '',
	].join('');
	const note = milestoneSettled(m, currency);
	return `<li class="mk-row ct-ms"><div class="mk-row__main"><span class="mk-row__title">${m.seq}. ${esc(m.title)}</span><span class="mk-row__price">${esc(formatAmount(m.amount, currency))}</span>${note ? `<span class="mk-row__meta">${esc(note)}</span>` : ''}</div>${pill(milestoneStatus(m.status))}<div class="ct-ms__act">${btns}</div></li>`;
}

export function milestonesHtml(c: Contract, a: Actions): string {
	return milestones(c)
		.map((m) => milestoneRowHtml(m, c.currency, a))
		.join('');
}

export function eventHtml(e: ContractEvent, me: string | null): string {
	const who = me && e.actor_id === me ? 'You' : !e.actor_role ? 'KBVE' : e.actor_role === 'staff' ? 'KBVE staff' : `The ${roleLabel(e.actor_role).toLowerCase()}`;
	const ms = e.milestone_seq !== undefined ? ` (milestone ${e.milestone_seq})` : '';
	const what = `${who} ${EVENT[e.kind] ?? e.kind.replace(/_/g, ' ')}${ms}`;
	const ver = e.kind === 'accepted' || e.kind === 'terms_changed' || e.kind === 'proposed' ? `, version ${e.terms_version}` : '';
	return `<li class="mk-row ct-ev"><div class="mk-row__main"><span class="mk-row__title">${esc(what + ver)}</span>${e.reason ? `<span class="mk-row__meta">${esc(e.reason)}</span>` : ''}</div><span class="mk-row__meta ct-ev__ledger">${e.ledger_id !== undefined ? `ledger ${e.ledger_id}` : ''}</span><time class="mk-row__when" datetime="${esc(e.at)}">${esc(formatRelative(e.at))}</time></li>`;
}

export const timeline = (events: readonly ContractEvent[]) => [...events].sort((a, b) => time(a.at) - time(b.at) || a.event_id - b.event_id);

export function listRowHtml(c: Contract, me: string | null): string {
	const role = roleOf(c, me);
	const other = role === 'poster' ? c.taker_id : role === 'taker' ? c.poster_id : c.poster_id;
	const meta = [role ? `You are the ${roleLabel(role).toLowerCase()}` : '', role === 'arbiter' ? `between ${short(c.poster_id)} and ${short(c.taker_id)}` : `with ${short(other)}`]
		.filter(Boolean)
		.join(', ');
	const n = c.milestones?.length ?? 0;
	return `<li class="mk-row"><div class="mk-row__main"><a class="mk-row__title" href="${contractHref(c.contract_id)}">${esc(title(c))}</a><span class="mk-row__meta">${esc(meta)}</span><span class="mk-row__price">${esc(`${formatAmount(c.total, c.currency)}, ${n} milestone${n === 1 ? '' : 's'}`)}</span></div>${pill(contractStatus(c.status))}<time class="mk-row__when" datetime="${esc(c.updated_at)}">${esc(formatRelative(c.updated_at))}</time></li>`;
}

export interface ListFilter {
	role: ContractRole | null;
	status: ContractStatus | null;
}

export function readFilter(search: string): ListFilter {
	const q = new URLSearchParams(search);
	const role = q.get('role');
	const status = q.get('status');
	return {
		role: (ROLES as readonly string[]).includes(role ?? '') ? (role as ContractRole) : null,
		status: (STATUSES as readonly string[]).includes(status ?? '') ? (status as ContractStatus) : null,
	};
}

export function filterSearch(f: ListFilter): string {
	const q = new URLSearchParams();
	if (f.role) q.set('role', f.role);
	if (f.status) q.set('status', f.status);
	const s = q.toString();
	return s ? `?${s}` : '';
}

export function emptyText(f: ListFilter): string {
	if (!f.role && !f.status) return 'No contracts yet. Propose one to someone you want to work with.';
	const parts = [f.status ? contractStatus(f.status)[0].toLowerCase() : '', f.role ? `as ${roleLabel(f.role).toLowerCase()}` : ''];
	return `No ${parts[0] || ''} contracts ${parts[1]}`.replace(/\s+/g, ' ').trim() + '.';
}

// Terms: one milestone per row, a title and a whole amount.

export interface TermsInput {
	milestones: { title: string; amount: string }[];
	arbiterFee: string;
	deadline: string;
}

export type Parsed<T> = { ok: true; value: T } | { ok: false; error: string };

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
export const isUuid = (s: string) => UUID.test(s.trim());

export interface Terms {
	milestones: { title: string; amount: number }[];
	total: number;
	arbiter_fee: number;
	deadline?: string;
}

export function parseTerms(input: TermsInput, now: number): Parsed<Terms> {
	const rows = input.milestones.filter((m) => m.title.trim() || m.amount.trim());
	if (!rows.length) return { ok: false, error: 'Add at least one milestone.' };
	if (rows.length > MAX_MILESTONES) return { ok: false, error: `A contract holds at most ${MAX_MILESTONES} milestones.` };
	const milestones: Terms['milestones'] = [];
	for (const [i, r] of rows.entries()) {
		const title = r.title.trim();
		if (!title || title.length > 120) return { ok: false, error: `Milestone ${i + 1} needs a title of 1 to 120 characters.` };
		const amount = wholeAmount(r.amount);
		if (!amount) return { ok: false, error: `Milestone ${i + 1} needs a whole amount above zero.` };
		milestones.push({ title, amount });
	}
	const total = milestones.reduce((n, m) => n + m.amount, 0);
	if (!Number.isSafeInteger(total)) return { ok: false, error: 'The total is too large.' };
	const fee = input.arbiterFee.trim() ? wholeAmount(input.arbiterFee) : 0;
	if (fee === null) return { ok: false, error: 'The arbiter fee is a whole amount, zero or more.' };
	if (fee * FEE_CAP_DIVISOR > total) return { ok: false, error: `The arbiter fee is at most a tenth of the total (${Math.floor(total / FEE_CAP_DIVISOR).toLocaleString('en-US')}).` };
	let deadline: string | undefined;
	if (input.deadline.trim()) {
		const t = Date.parse(input.deadline);
		if (!Number.isFinite(t)) return { ok: false, error: 'The deadline is not a date.' };
		if (t <= now) return { ok: false, error: 'The deadline must be in the future.' };
		deadline = new Date(t).toISOString();
	}
	return { ok: true, value: { milestones, total, arbiter_fee: fee, ...(deadline ? { deadline } : {}) } };
}

export interface ProposeInput extends TermsInput {
	asRole: string;
	counterparty: string;
	arbiter: string;
	currency: string;
}

export function parseProposal(input: ProposeInput, me: string, now: number): Parsed<ProposeBody> {
	const as_role = input.asRole === 'taker' ? 'taker' : 'poster';
	const counterparty = input.counterparty.trim();
	const arbiter = input.arbiter.trim();
	if (!isUuid(counterparty)) return { ok: false, error: 'The other party is a KBVE user id (a UUID).' };
	if (!isUuid(arbiter)) return { ok: false, error: 'The arbiter is a KBVE user id (a UUID).' };
	const ids = [me, counterparty, arbiter].map((s) => s.toLowerCase());
	if (new Set(ids).size < 3) return { ok: false, error: 'You, the other party and the arbiter must be three different people.' };
	const currency = input.currency === 'khash' ? 'khash' : 'credits';
	const t = parseTerms(input, now);
	if (!t.ok) return t;
	return {
		ok: true,
		value: {
			as_role,
			counterparty_id: counterparty,
			arbiter_id: arbiter,
			currency,
			milestones: t.value.milestones,
			arbiter_fee: t.value.arbiter_fee,
			...(t.value.deadline ? { deadline: t.value.deadline } : {}),
		},
	};
}

// The field holds no seconds.
const minute = (iso: string | undefined) => Math.floor(time(iso) / 60_000);

/** Only what differs from the contract goes up; the wallet refuses a change of nothing. */
export function termsChange(c: Contract, input: TermsInput & { arbiter: string }, now: number): Parsed<TermsBody> {
	const t = parseTerms(input, now);
	if (!t.ok) return t;
	const body: TermsBody = { terms_version: c.terms_version };
	const arbiter = input.arbiter.trim();
	if (!arbiter && !c.arbiter_id) return { ok: false, error: 'Name an arbiter; the last one stepped down.' };
	if (c.deadline && !t.value.deadline) return { ok: false, error: 'The deadline can be moved, not removed.' };
	if (arbiter && arbiter !== c.arbiter_id) {
		if (!isUuid(arbiter)) return { ok: false, error: 'The arbiter is a KBVE user id (a UUID).' };
		if (arbiter === c.poster_id || arbiter === c.taker_id) return { ok: false, error: 'The arbiter cannot be the poster or the taker.' };
		body.arbiter_id = arbiter;
	}
	const was = milestones(c).map((m) => [m.title, m.amount]);
	const next = t.value.milestones.map((m) => [m.title, m.amount]);
	if (JSON.stringify(was) !== JSON.stringify(next)) body.milestones = t.value.milestones;
	if (t.value.arbiter_fee !== c.arbiter_fee) body.arbiter_fee = t.value.arbiter_fee;
	if (t.value.deadline && minute(t.value.deadline) !== minute(c.deadline)) body.deadline = t.value.deadline;
	if (Object.keys(body).length === 1) return { ok: false, error: 'Nothing changed.' };
	return { ok: true, value: body };
}

export function parseDecision(raw: string, m: ContractMilestone): Parsed<number> {
	const n = wholeAmount(raw);
	if (n === null || n > m.amount) return { ok: false, error: `To the taker is a whole amount from 0 to ${m.amount.toLocaleString('en-US')}.` };
	return { ok: true, value: n };
}

export function termsTotalText(milestones: { amount: string }[], currency: string, fee: string): string {
	const total = milestones.reduce((n, m) => n + (wholeAmount(m.amount) ?? 0), 0);
	const f = wholeAmount(fee) ?? 0;
	if (milestones.some((m) => m.amount.trim() && !wholeAmount(m.amount))) return 'Every amount is a whole number above zero.';
	if (fee.trim() && wholeAmount(fee) === null) return 'The arbiter fee is a whole amount, zero or more.';
	if (!total) return 'The total is the sum of the milestones.';
	return `Total ${formatAmount(total, currency)}. The poster escrows ${formatAmount(total + f, currency)} with the arbiter fee, which is refunded unless the arbiter decides a dispute.`;
}

export type ContractStep = 'propose' | 'accept' | 'terms' | 'submit' | 'release' | 'dispute' | 'decide' | 'decline' | 'cancel';

const WHO_MAY: Record<ContractStep, string> = {
	propose: 'Only the poster or the taker proposes a contract.',
	accept: 'Only the poster, the taker and the arbiter accept these terms.',
	terms: 'Only the poster or the taker changes the terms.',
	submit: 'Only the taker submits a milestone.',
	release: 'Only the poster releases a milestone.',
	dispute: 'Only the poster or the taker opens a dispute.',
	decide: 'You cannot decide this dispute. The arbiter does until the deadline, and KBVE staff after.',
	decline: 'Only the arbiter steps down.',
	cancel: 'Only the poster or the taker cancels.',
};

const SENT: Record<ContractStep, string> = {
	propose: 'your proposal',
	accept: 'your acceptance',
	terms: 'your new terms',
	submit: 'the submission',
	release: 'the release',
	dispute: 'your dispute',
	decide: 'your decision',
	decline: 'your stepping down',
	cancel: 'your cancellation',
};

export function unknownText(step: ContractStep): string {
	const head = `No answer came back, so it is not known whether ${SENT[step]} went through.`;
	return step === 'propose'
		? `${head} Propose the same terms again to find out: they are only ever proposed once. Before you change them, look in My contracts.`
		: `${head} Check the contract before you try again; a repeat is never done twice.`;
}

/** Why the wallet refused. It answers a code and a fixed line, so the words for a contract are here. */
export function refusal(e: unknown, step: ContractStep, c: Contract | null, role: ContractRole | null, now: number): string {
	if (!(e instanceof RequestError) || outcomeUnknown(e)) return unknownText(step);
	const said = e.message || 'That did not go through.';
	switch (e.code) {
		case 'insufficient_funds': {
			const sum = c ? formatAmount(c.total + c.arbiter_fee, c.currency) : 'total';
			return role === 'poster'
				? `Your wallet does not hold the ${sum} that goes into escrow, so your acceptance was not recorded.`
				: `The poster's wallet does not hold the ${sum} that goes into escrow, so your acceptance was not recorded.`;
		}
		case 'not_authorized':
			return WHO_MAY[step];
		case 'not_found':
			return NO_CONTRACT;
		case 'conflict':
			if (step === 'accept' && c?.deadline && time(c.deadline) <= now) return 'The deadline to accept has passed. A party can propose new terms.';
			return 'The contract changed after you opened it, so nothing was done. Check it again below.';
		case 'account_missing':
			if (step === 'propose') return 'The other party or the arbiter has no KBVE wallet. Check both user ids.';
			return 'Someone named in this contract has no KBVE wallet.';
		case 'invalid_argument':
			if (said !== 'invalid argument') return said;
			if (step === 'propose' || step === 'terms') return 'The wallet refused these terms. The arbiter must be someone KBVE has approved to arbitrate.';
			if (step === 'accept')
				return role === 'arbiter'
					? 'You are not approved to arbitrate, so you cannot accept.'
					: 'The arbiter is no longer approved to arbitrate. Change the terms to name another.';
	}
	return said;
}

export const NO_CONTRACT = 'There is no such contract, or you are not part of it.';

export const loadFailure = (e: unknown): string =>
	e instanceof RequestError && e.status === 404
		? NO_CONTRACT
		: `This contract could not load (${e instanceof Error ? e.message : 'failed'}).`;
