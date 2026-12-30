import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import { RequestError } from '../dashboard/sessionFetch';
import { dropNulls, parseContracts, parseDetail, type Contract, type ContractEvent } from './contractClient';
import {
	acceptanceText,
	actions,
	dollars,
	emptyText,
	eventHtml,
	filterSearch,
	formatAmount,
	listRowHtml,
	loadFailure,
	milestonesHtml,
	nextStep,
	parseDecision,
	parseProposal,
	parseTerms,
	parties,
	readContractId,
	readFilter,
	refusal,
	termsChange,
	timeline,
} from './contractView';

const NOW = Date.parse('2026-12-16T12:00:00Z');
const inH = (h: number) => new Date(NOW + h * 3_600_000).toISOString();

beforeAll(() => {
	vi.useFakeTimers();
	vi.setSystemTime(NOW);
});
afterAll(() => vi.useRealTimers());

const POSTER = '11111111-1111-4111-8111-111111111111';
const TAKER = '22222222-2222-4222-8222-222222222222';
const ARBITER = '33333333-3333-4333-8333-333333333333';
const STAFF = '44444444-4444-4444-8444-444444444444';
const MANAGE = 0x800;
const VIEW = 0x400;
const CID = '0193a7a4-0000-7000-8000-000000000001';

const contract = (over: Partial<Contract> = {}): Contract => ({
	contract_id: CID,
	poster_id: POSTER,
	taker_id: TAKER,
	arbiter_id: ARBITER,
	currency: 'credits',
	total: 3_000_000,
	arbiter_fee: 100_000,
	status: 'proposed',
	terms_version: 2,
	escalated: false,
	created_at: inH(-5),
	updated_at: inH(-1),
	milestones: [
		{ seq: 2, title: 'Final art', amount: 2_000_000, status: 'open' },
		{ seq: 1, title: 'Sketches', amount: 1_000_000, status: 'open' },
	],
	...over,
});

const ms = (statuses: string[]) =>
	statuses.map((status, i) => ({ seq: i + 1, title: `Part ${i + 1}`, amount: 1_000_000, status }));

describe('money', () => {
	it('prices credits in dollars at a million to the dollar', () => {
		expect(dollars(1_000_000)).toBe('$1.00');
		expect(dollars(2_500_000)).toBe('$2.50');
		expect(dollars(1)).toBe('$0.000001');
		expect(formatAmount(3_000_000, 'credits')).toBe('3,000,000 credits ($3.00)');
		expect(formatAmount(40, 'khash')).toBe('40 KHash');
		expect(formatAmount(undefined, 'credits')).toBe('—');
	});
});

describe('readContractId', () => {
	it('takes a uuid and nothing else', () => {
		expect(readContractId(`?id=${CID}`)).toBe(CID);
		expect(readContractId('?id=42')).toBeNull();
		expect(readContractId('?id=<script>')).toBeNull();
		expect(readContractId('')).toBeNull();
	});
});

describe('wire', () => {
	it('reads the nulls the wallet writes as missing', () => {
		expect(dropNulls({ a: null, b: [{ c: null, d: 1 }] })).toEqual({ b: [{ d: 1 }] });
		const d = parseDetail({
			contract: { ...contract(), arbiter_id: null, deadline: null, poster_cancel_requested_at: null },
			events: [{ event_id: 1, kind: 'proposed', actor_id: POSTER, actor_role: 'poster', terms_version: 1, milestone_seq: null, reason: null, ledger_id: null, at: inH(-5) }],
		});
		expect(d.contract.arbiter_id).toBeUndefined();
		expect(d.events).toHaveLength(1);
		expect(parseContracts({ contracts: [contract()] })).toHaveLength(1);
		expect(parseContracts([contract()])).toHaveLength(1);
	});

	it('reads an escalation the dispute sweep logged, which names no actor', () => {
		const swept = { event_id: 9, kind: 'escalated', terms_version: 1, reason: 'dispute_deadline passed', at: inH(-1) };
		const [e] = parseDetail({ contract: contract({ status: 'disputed', escalated: true }), events: [swept] }).events;
		expect(eventHtml(e, POSTER)).toContain('KBVE sent the dispute to staff');
	});
});

describe('actions: who sees which step', () => {
	const only = (a: ReturnType<typeof actions>) =>
		Object.entries(a)
			.filter(([k, v]) => !['role', 'staff'].includes(k) && (Array.isArray(v) ? v.length : v))
			.map(([k]) => k)
			.sort();

	it('a proposal: parties accept, change terms or cancel; the arbiter accepts or declines', () => {
		const c = contract();
		expect(only(actions(c, POSTER, NOW))).toEqual(['accept', 'cancel', 'changeTerms']);
		expect(only(actions(c, TAKER, NOW))).toEqual(['accept', 'cancel', 'changeTerms']);
		expect(only(actions(c, ARBITER, NOW))).toEqual(['accept', 'decline']);
		expect(only(actions(c, STAFF, NOW))).toEqual([]);
		expect(only(actions(c, null, NOW))).toEqual([]);
	});

	it('does not ask a party to accept a version it already accepted, or one past its deadline', () => {
		expect(actions(contract({ poster_accepted_at: inH(-1) }), POSTER, NOW).accept).toBe(false);
		expect(actions(contract({ deadline: inH(-1) }), TAKER, NOW).accept).toBe(false);
	});

	it('an active contract: the taker submits open work, the poster releases submitted work', () => {
		const c = contract({ status: 'active', activated_at: inH(-2), milestones: ms(['open', 'submitted', 'released']) });
		expect(actions(c, TAKER, NOW)).toMatchObject({ submit: [1], release: [], dispute: true, cancel: true, accept: false });
		expect(actions(c, POSTER, NOW)).toMatchObject({ submit: [], release: [2], dispute: true, cancel: true });
		expect(only(actions(c, ARBITER, NOW))).toEqual([]);
		expect(only(actions(c, STAFF, NOW))).toEqual([]);
	});

	it('a party that asked to cancel waits on the other', () => {
		const c = contract({ status: 'active', poster_cancel_requested_at: inH(-1) });
		expect(actions(c, POSTER, NOW)).toMatchObject({ cancel: false, cancelAsked: true });
		expect(actions(c, TAKER, NOW)).toMatchObject({ cancel: true, cancelAsked: false });
	});

	it('a dispute: the arbiter decides unsettled milestones before the deadline, staff after', () => {
		const c = contract({ status: 'disputed', dispute_opened_at: inH(-1), dispute_deadline: inH(100), milestones: ms(['submitted', 'open', 'released']) });
		expect(actions(c, ARBITER, NOW)).toMatchObject({ decide: [1, 2], decline: true });
		expect(actions(c, STAFF, NOW).decide).toEqual([]);
		expect(actions(c, POSTER, NOW)).toMatchObject({ release: [1], decide: [], dispute: false, cancel: false });
		expect(only(actions(c, TAKER, NOW))).toEqual([]);

		const late = contract({ ...c, dispute_deadline: inH(-1) });
		expect(actions(late, ARBITER, NOW).decide).toEqual([]);
		expect(actions(late, STAFF, NOW, MANAGE)).toMatchObject({ staff: true, decide: [1, 2] });
		expect(actions(late, STAFF, NOW, VIEW)).toMatchObject({ staff: true, decide: [] });
		expect(actions(late, STAFF, NOW).decide).toEqual([]);

		const sent = contract({ ...c, escalated: true });
		expect(actions(sent, ARBITER, NOW)).toMatchObject({ decide: [], decline: false });
		expect(actions(sent, STAFF, NOW, 0x40000000).decide).toEqual([1, 2]);
		expect(actions(sent, TAKER, NOW, MANAGE).decide).toEqual([]);
	});

	it('a finished contract offers nothing', () => {
		for (const status of ['completed', 'cancelled'])
			for (const who of [POSTER, TAKER, ARBITER, STAFF]) expect(only(actions(contract({ status }), who, NOW))).toEqual([]);
	});
});

describe('nextStep', () => {
	it('names who the proposal waits on', () => {
		const c = contract({ taker_accepted_at: inH(-1) });
		expect(nextStep(c, actions(c, POSTER, NOW), NOW)).toBe('Waiting on you and the arbiter to accept version 2.');
		expect(nextStep(c, actions(c, TAKER, NOW), NOW)).toBe('Waiting on the poster and arbiter to accept version 2.');
		const gone = contract({ arbiter_id: undefined });
		expect(nextStep(gone, actions(gone, POSTER, NOW), NOW)).toMatch(/names a new one/);
	});

	it('says when the other party asked to cancel', () => {
		const c = contract({ status: 'active', taker_cancel_requested_at: inH(-1) });
		expect(nextStep(c, actions(c, POSTER, NOW), NOW)).toBe('The taker asked to cancel; it cancels once you ask too.');
		expect(nextStep(c, actions(c, ARBITER, NOW), NOW)).toBe('The taker asked to cancel; it cancels once the poster asks too.');
	});
});

describe('parties', () => {
	const events: ContractEvent[] = [
		{ event_id: 1, kind: 'accepted', actor_id: TAKER, actor_role: 'taker', terms_version: 1, at: inH(-4) },
		{ event_id: 2, kind: 'terms_changed', actor_id: POSTER, actor_role: 'poster', terms_version: 2, at: inH(-3) },
		{ event_id: 3, kind: 'accepted', actor_id: POSTER, actor_role: 'poster', terms_version: 2, at: inH(-3) },
	];

	it('says which version each party accepted', () => {
		const c = contract({ poster_accepted_at: inH(-3) });
		const [p, t, a] = parties(c, events, TAKER);
		expect(acceptanceText(p, c)).toBe('Accepted version 2 3h ago');
		expect(t.you).toBe(true);
		expect(acceptanceText(t, c)).toBe('Accepted version 1; version 2 waits');
		expect(acceptanceText(a, c)).toBe('Version 2 waits');
	});

	it('counts proposing as accepting the first version', () => {
		const c = contract();
		const [p] = parties(c, [{ event_id: 1, kind: 'proposed', actor_id: POSTER, actor_role: 'poster', terms_version: 1, at: inH(-4) }], TAKER);
		expect(acceptanceText(p, c)).toBe('Accepted version 1; version 2 waits');
	});
});

describe('rows', () => {
	it('draws milestones in order with only the viewer’s buttons', () => {
		const c = contract({ status: 'active', milestones: ms(['submitted', 'open']) });
		const poster = milestonesHtml(c, actions(c, POSTER, NOW));
		expect(poster.indexOf('Part 1')).toBeLessThan(poster.indexOf('Part 2'));
		expect(poster).toContain('data-ct-release="1"');
		expect(poster).not.toContain('data-ct-submit');
		const taker = milestonesHtml(c, actions(c, TAKER, NOW));
		expect(taker).toContain('data-ct-submit="2"');
		expect(taker).not.toContain('data-ct-release');
		expect(poster).toContain('1,000,000 credits ($1.00)');
	});

	it('tells a split milestone by where it went', () => {
		const c = contract({ status: 'completed', milestones: [{ seq: 1, title: 'X', amount: 1_000_000, status: 'split', to_taker: 600_000, to_poster: 400_000 }] });
		expect(milestonesHtml(c, actions(c, POSTER, NOW))).toContain('600,000 credits ($0.60) to the taker');
	});

	it('writes the timeline oldest first, naming you and the escrow move', () => {
		const ev = timeline([
			{ event_id: 2, kind: 'activated', actor_id: ARBITER, actor_role: 'arbiter', terms_version: 1, ledger_id: 77, at: inH(-1) },
			{ event_id: 1, kind: 'proposed', actor_id: POSTER, actor_role: 'poster', terms_version: 1, at: inH(-2) },
		]);
		expect(ev.map((e) => e.event_id)).toEqual([1, 2]);
		expect(eventHtml(ev[0], POSTER)).toContain('You proposed the contract, version 1');
		expect(eventHtml(ev[1], POSTER)).toContain('ledger 77');
		expect(eventHtml({ ...ev[0], reason: '<b>x</b>' }, null)).toContain('&lt;b&gt;');
	});

	it('lists a contract by its work, the viewer’s role and the total', () => {
		const html = listRowHtml(contract(), TAKER);
		expect(html).toContain('Sketches and 1 more');
		expect(html).toContain('You are the taker, with 11111111');
		expect(html).toContain('3,000,000 credits ($3.00), 2 milestones');
		expect(html).toContain(`/market/contracts/view/?id=${CID}`);
	});
});

describe('filters', () => {
	it('reads and writes role and status in the address', () => {
		expect(readFilter('?role=arbiter&status=disputed')).toEqual({ role: 'arbiter', status: 'disputed' });
		expect(readFilter('?role=staff&status=x')).toEqual({ role: null, status: null });
		expect(filterSearch({ role: 'taker', status: null })).toBe('?role=taker');
		expect(filterSearch({ role: null, status: null })).toBe('');
		expect(emptyText({ role: 'poster', status: 'active' })).toBe('No active contracts as poster.');
	});
});

describe('terms', () => {
	const input = { milestones: [{ title: 'A', amount: '1,000,000' }, { title: '', amount: '' }], arbiterFee: '100000', deadline: '' };

	it('sums whole milestones and holds the fee to a tenth', () => {
		expect(parseTerms(input, NOW)).toEqual({ ok: true, value: { milestones: [{ title: 'A', amount: 1_000_000 }], total: 1_000_000, arbiter_fee: 100_000 } });
		expect(parseTerms({ ...input, arbiterFee: '100001' }, NOW).ok).toBe(false);
		expect(parseTerms({ ...input, milestones: [{ title: 'A', amount: '1.5' }] }, NOW).ok).toBe(false);
		expect(parseTerms({ ...input, milestones: [{ title: '', amount: '5' }] }, NOW).ok).toBe(false);
		expect(parseTerms({ ...input, milestones: [] }, NOW).ok).toBe(false);
		expect(parseTerms({ ...input, deadline: inH(-1) }, NOW).ok).toBe(false);
		expect(parseTerms({ ...input, deadline: inH(24) }, NOW)).toMatchObject({ ok: true, value: { deadline: inH(24) } });
	});

	it('proposes with three distinct people, credits by default', () => {
		const p = parseProposal({ ...input, asRole: 'poster', counterparty: TAKER, arbiter: ARBITER, currency: '' }, POSTER, NOW);
		expect(p).toEqual({
			ok: true,
			value: { as_role: 'poster', counterparty_id: TAKER, arbiter_id: ARBITER, currency: 'credits', milestones: [{ title: 'A', amount: 1_000_000 }], arbiter_fee: 100_000 },
		});
		expect(parseProposal({ ...input, asRole: 'taker', counterparty: TAKER, arbiter: ARBITER, currency: 'khash' }, TAKER, NOW).ok).toBe(false);
		expect(parseProposal({ ...input, asRole: 'poster', counterparty: 'bob', arbiter: ARBITER, currency: '' }, POSTER, NOW).ok).toBe(false);
	});

	it('sends only what changed, against the version it read', () => {
		const c = contract();
		const same = { milestones: [{ title: 'Sketches', amount: '1000000' }, { title: 'Final art', amount: '2000000' }], arbiterFee: '100000', deadline: '', arbiter: ARBITER };
		expect(termsChange(c, same, NOW)).toEqual({ ok: false, error: 'Nothing changed.' });
		expect(termsChange(c, { ...same, arbiterFee: '0' }, NOW)).toEqual({ ok: true, value: { terms_version: 2, arbiter_fee: 0 } });
		expect(termsChange(c, { ...same, arbiter: STAFF }, NOW)).toEqual({ ok: true, value: { terms_version: 2, arbiter_id: STAFF } });
		expect(termsChange(c, { ...same, arbiter: TAKER }, NOW).ok).toBe(false);
		const dated = contract({ deadline: '2026-12-20T09:30:45.123Z' });
		expect(termsChange(dated, { ...same, deadline: '2026-12-20T09:30:00Z' }, NOW)).toEqual({ ok: false, error: 'Nothing changed.' });
		expect(termsChange(dated, { ...same, arbiterFee: '0' }, NOW)).toEqual({ ok: false, error: 'The deadline can be moved, not removed.' });
		expect(termsChange(contract({ arbiter_id: undefined }), { ...same, arbiter: '', arbiterFee: '0' }, NOW)).toMatchObject({ ok: false, error: expect.stringMatching(/Name an arbiter/) });
	});

	it('decides a whole share of the milestone', () => {
		const m = { seq: 1, title: 'A', amount: 100, status: 'open' };
		expect(parseDecision('60', m)).toEqual({ ok: true, value: 60 });
		expect(parseDecision('0', m)).toEqual({ ok: true, value: 0 });
		expect(parseDecision('101', m).ok).toBe(false);
		expect(parseDecision('x', m).ok).toBe(false);
	});
});

describe('refusals', () => {
	const no = (code: string, message = code, status = 409) => new RequestError(message, status, code);

	it('says who may, what moved, and whose wallet is short', () => {
		const c = contract();
		expect(refusal(no('not_authorized'), 'release', c, 'taker', NOW)).toBe('Only the poster releases a milestone.');
		expect(refusal(no('conflict'), 'submit', c, 'taker', NOW)).toMatch(/changed after you opened it/);
		expect(refusal(no('conflict'), 'accept', contract({ deadline: inH(-1) }), 'taker', NOW)).toMatch(/deadline to accept has passed/);
		expect(refusal(no('insufficient_funds'), 'accept', c, 'poster', NOW)).toContain('Your wallet does not hold the 3,100,000 credits ($3.10)');
		expect(refusal(no('insufficient_funds'), 'accept', c, 'arbiter', NOW)).toContain("The poster's wallet does not hold");
	});

	it('calls an outcome unknown when the wallet itself did not answer', () => {
		for (const e of [new TypeError('Failed to fetch'), new RequestError('request timed out', 408), new RequestError('', 504), no('internal', 'internal error', 500)]) {
			expect(refusal(e, 'propose', null, null, NOW)).toMatch(/not known whether your proposal went through/);
			expect(refusal(e, 'release', contract(), 'poster', NOW)).toMatch(/not known whether the release went through/);
		}
	});

	it('names the arbiter when the wallet only says the argument is invalid', () => {
		const bad = no('invalid_argument', 'invalid argument', 400);
		expect(refusal(bad, 'propose', null, null, NOW)).toMatch(/approved to arbitrate/);
		expect(refusal(bad, 'accept', contract(), 'arbiter', NOW)).toMatch(/^You are not approved/);
		expect(refusal(no('invalid_argument', 'deadline must be an RFC 3339 time', 400), 'propose', null, null, NOW)).toBe('deadline must be an RFC 3339 time');
	});

	it('keeps any other message, and tells a stranger there is nothing here for them', () => {
		expect(refusal(new RequestError('Your session has ended; sign in again.', 401), 'accept', contract(), 'taker', NOW)).toBe('Your session has ended; sign in again.');
		expect(loadFailure(new RequestError('HTTP 404', 404))).toBe('There is no such contract, or you are not part of it.');
		expect(loadFailure(new RequestError('HTTP 503', 503))).toBe('This contract could not load (HTTP 503).');
	});
});
