// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth, AuthPresets } from '@kbve/droid/state/auth';
import { $staffPermissions } from '@kbve/droid/state/staff';
import { contractClient, type Contract, type ContractDetail } from './contractClient';
import { RequestError } from '../dashboard/sessionFetch';
import { bindContractDetail, type DetailDeps } from './contractDetailBind';
import { bindContractList, type ListDeps } from './contractListBind';
import { bindContractPropose, type ProposeDeps } from './contractProposeBind';

const flush = async () => {
	for (let i = 0; i < 8; i++) await new Promise((r) => setTimeout(r, 0));
};
const NOW = Date.parse('2026-12-16T12:00:00Z');
const inH = (h: number) => new Date(NOW + h * 3_600_000).toISOString();

const POSTER = '11111111-1111-4111-8111-111111111111';
const TAKER = '22222222-2222-4222-8222-222222222222';
const ARBITER = '33333333-3333-4333-8333-333333333333';
const STAFF = '44444444-4444-4444-8444-444444444444';
const CID = '0193a7a4-0000-7000-8000-000000000001';

const contract = (over: Partial<Contract> = {}): Contract => ({
	contract_id: CID,
	poster_id: POSTER,
	taker_id: TAKER,
	arbiter_id: ARBITER,
	currency: 'credits',
	total: 2_000_000,
	arbiter_fee: 0,
	status: 'proposed',
	terms_version: 1,
	escalated: false,
	created_at: inH(-5),
	updated_at: inH(-1),
	milestones: [
		{ seq: 1, title: 'Sketches', amount: 1_000_000, status: 'open' },
		{ seq: 2, title: 'Final art', amount: 1_000_000, status: 'open' },
	],
	...over,
});

const TERMS = `
	<input name="arbiter" />
	<ol data-ct-ms-rows></ol>
	<template data-ct-ms-tpl><li data-ct-ms-row><input name="ms_title" /><input name="ms_amount" /><button type="button" data-ct-ms-remove></button></li></template>
	<button type="button" data-ct-ms-add></button>
	<input name="arbiter_fee" value="0" /><input name="deadline" />
	<p data-ct-total></p>`;

function detailPage(): HTMLElement {
	document.body.innerHTML = `
	<div data-contract-detail data-ct-view="loading">
		<div data-ct-hero></div>
		<p data-ct-only="loading ready" data-ct-next></p>
		<div data-ct-only="error" hidden><p data-ct-status-text></p><button data-ct-retry></button></div>
		<div data-ct-only="missing" hidden></div>
		<div data-ct-only="unauthenticated" hidden></div>
		<span data-ct-stat="total"></span><span data-ct-stat-note="total"></span>
		<span data-ct-stat="fee"></span><span data-ct-stat-note="fee"></span>
		<span data-ct-stat="settled"></span><span data-ct-stat-note="settled"></span>
		<span data-ct-stat="deadline"></span><span data-ct-stat-note="deadline"></span>
		<ol data-ct-ms data-sk></ol>
		<div data-ct-party="poster"></div><div data-ct-party="taker"></div><div data-ct-party="arbiter"></div>
		<div data-ct-acts>
			<p data-ct-none></p>
			<button data-ct-accept hidden></button>
			<button data-ct-open="terms" hidden></button>
			<button data-ct-open="dispute" hidden></button>
			<button data-ct-decline hidden></button>
			<button data-ct-cancel hidden></button>
		</div>
		<form data-ct-form="terms" hidden>${TERMS}<button type="submit">go</button><button type="button" data-ct-close></button></form>
		<form data-ct-form="dispute" hidden><textarea name="reason"></textarea><button type="submit">go</button></form>
		<form data-ct-form="decide" hidden><p data-ct-decide-what></p><input name="to_taker" /><span data-ct-decide-note></span><textarea name="reason"></textarea><button type="submit">go</button></form>
		<p data-ct-msg hidden></p>
		<ol data-ct-events data-sk></ol>
	</div>`;
	return document.querySelector('[data-contract-detail]')!;
}

const q = <T extends Element = HTMLElement>(root: HTMLElement, sel: string) => root.querySelector<T>(sel)!;
const shown = (root: HTMLElement, sel: string) => !q(root, sel).hidden;
const signIn = async (id: string) => {
	$auth.set({ ...$auth.get(), tone: 'auth', id });
	await flush();
};

const signOut = async () => {
	$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
	await flush();
};

function detailDeps(c: Contract, search = `?id=${CID}`) {
	const d: ContractDetail = { contract: c, events: [{ event_id: 1, kind: 'proposed', actor_id: POSTER, actor_role: 'poster', terms_version: 1, at: inH(-5) }] };
	const client = {
		token: async () => 't',
		detail: vi.fn(async () => d),
		changeTerms: vi.fn(async () => undefined),
		accept: vi.fn(async () => undefined),
		submit: vi.fn(async () => undefined),
		release: vi.fn(async () => undefined),
		dispute: vi.fn(async () => undefined),
		decide: vi.fn(async () => undefined),
		decline: vi.fn(async () => undefined),
		cancel: vi.fn(async () => undefined),
		walletChanged: vi.fn(),
	};
	const deps: DetailDeps = { client, now: () => NOW, search: () => search, confirm: () => true };
	return { deps, client };
}

const visibleActs = (root: HTMLElement) =>
	['[data-ct-accept]', '[data-ct-open="terms"]', '[data-ct-open="dispute"]', '[data-ct-decline]', '[data-ct-cancel]']
		.filter((s) => shown(root, s))
		.concat(Array.from(root.querySelectorAll('[data-ct-ms] button')).map((b) => b.getAttributeNames().find((n) => n.startsWith('data-ct-'))!));

describe('contractClient', () => {
	it('sends a terms change with no milestones as an empty list, which the wallet reads as unchanged', async () => {
		const sent = vi.spyOn(globalThis, 'fetch').mockResolvedValue(new Response(null, { status: 204 }));
		await contractClient.changeTerms('t', CID, { terms_version: 2, arbiter_fee: 5 });
		expect(JSON.parse(String(sent.mock.calls[0][1]?.body))).toEqual({ terms_version: 2, arbiter_fee: 5, milestones: [] });
		sent.mockRestore();
	});

	it('sends the last event the viewer read with a cancel and a decline', async () => {
		const sent = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => new Response(null, { status: 204 }));
		await contractClient.cancel('t', CID, 7);
		await contractClient.decline('t', CID, 8, 'busy');
		expect(sent.mock.calls.map((c) => JSON.parse(String(c[1]?.body)))).toEqual([
			{ last_event_id: 7, reason: null },
			{ last_event_id: 8, reason: 'busy' },
		]);
		sent.mockRestore();
	});
});

describe('bindContractDetail', () => {
	beforeEach(() => {
		$staffPermissions.set(null);
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('asks for an id, and asks a visitor to sign in', async () => {
		let root = detailPage();
		const a = detailDeps(contract(), '');
		let off = bindContractDetail(root, a.deps, async () => {});
		await flush();
		expect(root.dataset['ctView']).toBe('missing');
		off();

		root = detailPage();
		const b = detailDeps(contract());
		off = bindContractDetail(root, b.deps, async () => {});
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['ctView']).toBe('unauthenticated');
		expect(b.client.detail).not.toHaveBeenCalled();
		off();
	});

	it('draws terms, money in dollars, acceptances and the timeline', async () => {
		const root = detailPage();
		const off = bindContractDetail(root, detailDeps(contract({ taker_accepted_at: inH(-1) })).deps, async () => {});
		await signIn(POSTER);
		expect(root.dataset['ctView']).toBe('ready');
		expect(q(root, '[data-ct-hero]').textContent).toContain('Sketches and 1 more');
		expect(q(root, '[data-ct-stat="total"]').textContent).toBe('2,000,000 credits ($2.00)');
		expect(q(root, '[data-ct-ms]').querySelectorAll('li')).toHaveLength(2);
		expect(q(root, '[data-ct-ms]').hasAttribute('data-sk')).toBe(false);
		expect(q(root, '[data-ct-party="taker"]').textContent).toContain('Accepted version 1');
		expect(q(root, '[data-ct-party="poster"]').textContent).toContain('you');
		expect(q(root, '[data-ct-events]').textContent).toContain('You proposed the contract');
		off();
	});

	const cases: [string, Contract, string, string[]][] = [
		['proposal, poster', contract(), POSTER, ['[data-ct-accept]', '[data-ct-open="terms"]', '[data-ct-cancel]']],
		['proposal, arbiter', contract(), ARBITER, ['[data-ct-accept]', '[data-ct-decline]']],
		['proposal, staff', contract(), STAFF, []],
		['active, taker', contract({ status: 'active', activated_at: inH(-1) }), TAKER, ['[data-ct-open="dispute"]', '[data-ct-cancel]', 'data-ct-submit', 'data-ct-submit']],
		[
			'active, poster',
			contract({ status: 'active', activated_at: inH(-1), milestones: [{ seq: 1, title: 'A', amount: 2_000_000, status: 'submitted' }] }),
			POSTER,
			['[data-ct-open="dispute"]', '[data-ct-cancel]', 'data-ct-release'],
		],
		['active, arbiter', contract({ status: 'active', activated_at: inH(-1) }), ARBITER, []],
		['dispute, arbiter', contract({ status: 'disputed', activated_at: inH(-2), dispute_opened_at: inH(-1), dispute_deadline: inH(100) }), ARBITER, ['[data-ct-decline]', 'data-ct-decide', 'data-ct-decide']],
		['dispute, taker', contract({ status: 'disputed', activated_at: inH(-2), dispute_opened_at: inH(-1), dispute_deadline: inH(100) }), TAKER, []],
		['completed, poster', contract({ status: 'completed' }), POSTER, []],
	];

	it.each(cases)('%s sees only its own steps', async (_, c, who, want) => {
		const root = detailPage();
		const off = bindContractDetail(root, detailDeps(c).deps, async () => {});
		await signIn(who);
		expect(visibleActs(root)).toEqual(want);
		expect(shown(root, '[data-ct-none]')).toBe(want.length === 0 || want.every((w) => w.startsWith('data-')));
		off();
	});

	it('offers a decision to staff who may decide, once that is known, and never to staff who only read', async () => {
		const c = contract({ status: 'disputed', escalated: true, activated_at: inH(-2), dispute_opened_at: inH(-1), dispute_deadline: inH(100) });
		const root = detailPage();
		const off = bindContractDetail(root, detailDeps(c).deps, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: STAFF, flags: AuthPresets.STAFF });
		await flush();
		const hold = (bitmask: number, user_id = STAFF) => $staffPermissions.set({ bitmask, user_id, cached_at: NOW });
		expect(visibleActs(root)).toEqual([]);
		hold(0x400);
		expect(visibleActs(root)).toEqual([]);
		hold(0x800, POSTER);
		expect(visibleActs(root)).toEqual([]);
		hold(0x800);
		expect(visibleActs(root)).toEqual(['data-ct-decide', 'data-ct-decide']);
		off();
	});

	it('the second party to ask cancels the contract', async () => {
		const root = detailPage();
		const { deps } = detailDeps(contract({ status: 'active', activated_at: inH(-1), taker_cancel_requested_at: inH(-1) }));
		const confirm = vi.fn(() => true);
		const off = bindContractDetail(root, { ...deps, confirm }, async () => {});
		await signIn(POSTER);
		expect(q(root, '[data-ct-cancel]').textContent).toBe('Cancel contract');
		q<HTMLButtonElement>(root, '[data-ct-cancel]').click();
		await flush();
		expect(confirm).toHaveBeenCalledWith(expect.stringContaining('The taker already asked'));
		expect(q(root, '[data-ct-msg]').textContent).toBe('Contract cancelled.');
		off();
	});

	it('accepts the version it shows and re-reads', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract({ terms_version: 3 }));
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(TAKER);
		q<HTMLButtonElement>(root, '[data-ct-accept]').click();
		await flush();
		expect(client.accept).toHaveBeenCalledWith('t', CID, 3, expect.any(String));
		expect(client.detail).toHaveBeenCalledTimes(2);
		expect(q(root, '[data-ct-msg]').textContent).toBe('You accepted version 3.');
		off();
	});

	it('submits and releases milestones; a release tells the wallet', async () => {
		const c = contract({ status: 'active', activated_at: inH(-1), milestones: [{ seq: 1, title: 'A', amount: 1_000_000, status: 'submitted' }, { seq: 2, title: 'B', amount: 1_000_000, status: 'open' }] });
		let root = detailPage();
		const t = detailDeps(c);
		let off = bindContractDetail(root, t.deps, async () => {});
		await signIn(TAKER);
		q<HTMLButtonElement>(root, '[data-ct-submit="2"]').click();
		await flush();
		expect(t.client.submit).toHaveBeenCalledWith('t', CID, 2);
		expect(t.client.walletChanged).not.toHaveBeenCalled();
		off();

		root = detailPage();
		const p = detailDeps(c);
		off = bindContractDetail(root, p.deps, async () => {});
		await signIn(POSTER);
		q<HTMLButtonElement>(root, '[data-ct-release="1"]').click();
		await flush();
		expect(p.client.release).toHaveBeenCalledWith('t', CID, 1, expect.any(String));
		expect(p.client.walletChanged).toHaveBeenCalled();
		off();
	});

	it('does nothing when the viewer does not confirm', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract());
		deps.confirm = () => false;
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(POSTER);
		q<HTMLButtonElement>(root, '[data-ct-cancel]').click();
		await flush();
		expect(client.cancel).not.toHaveBeenCalled();
		off();
	});

	it('opens a dispute with a reason, and refuses one without', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract({ status: 'active', activated_at: inH(-1) }));
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(TAKER);
		q<HTMLButtonElement>(root, '[data-ct-open="dispute"]').click();
		expect(shown(root, '[data-ct-form="dispute"]')).toBe(true);
		q<HTMLButtonElement>(root, '[data-ct-form="dispute"] button[type="submit"]').click();
		await flush();
		expect(client.dispute).not.toHaveBeenCalled();
		expect(q(root, '[data-ct-msg]').dataset['tone']).toBe('crit');
		q<HTMLTextAreaElement>(root, '[data-ct-form="dispute"] textarea').value = 'Never delivered';
		q<HTMLButtonElement>(root, '[data-ct-form="dispute"] button[type="submit"]').click();
		await flush();
		expect(client.dispute).toHaveBeenCalledWith('t', CID, 'Never delivered');
		expect(shown(root, '[data-ct-form="dispute"]')).toBe(false);
		off();
	});

	it('the arbiter decides a milestone within its amount', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract({ status: 'disputed', activated_at: inH(-2), dispute_opened_at: inH(-1), dispute_deadline: inH(100) }));
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(ARBITER);
		q<HTMLButtonElement>(root, '[data-ct-decide="2"]').click();
		expect(q(root, '[data-ct-decide-what]').textContent).toContain('Final art');
		const amount = q<HTMLInputElement>(root, '[name="to_taker"]');
		q<HTMLTextAreaElement>(root, '[data-ct-form="decide"] textarea').value = 'Half done';
		amount.value = '5000000';
		q<HTMLButtonElement>(root, '[data-ct-form="decide"] button[type="submit"]').click();
		await flush();
		expect(client.decide).not.toHaveBeenCalled();
		amount.value = '500000';
		q<HTMLButtonElement>(root, '[data-ct-form="decide"] button[type="submit"]').click();
		await flush();
		expect(client.decide).toHaveBeenCalledWith('t', CID, 2, 500_000, 'Half done', expect.any(String));
		expect(client.walletChanged).toHaveBeenCalled();
		off();
	});

	it('the arbiter declines; a party changes terms against the version it read', async () => {
		let root = detailPage();
		const a = detailDeps(contract());
		let off = bindContractDetail(root, a.deps, async () => {});
		await signIn(ARBITER);
		q<HTMLButtonElement>(root, '[data-ct-decline]').click();
		await flush();
		expect(a.client.decline).toHaveBeenCalledWith('t', CID, 1);
		expect(root.dataset['ctView']).toBe('error');
		expect(q(root, '[data-ct-status-text]').textContent).toContain('You stepped down');
		off();

		root = detailPage();
		const p = detailDeps(contract({ terms_version: 4 }));
		off = bindContractDetail(root, p.deps, async () => {});
		await signIn(POSTER);
		q<HTMLButtonElement>(root, '[data-ct-open="terms"]').click();
		const rows = root.querySelectorAll('[data-ct-ms-row]');
		expect(rows).toHaveLength(2);
		expect(q<HTMLInputElement>(root, '[data-ct-form="terms"] [name="arbiter"]').value).toBe(ARBITER);
		rows[1].querySelector<HTMLInputElement>('[name="ms_amount"]')!.value = '1500000';
		q<HTMLButtonElement>(root, '[data-ct-form="terms"] button[type="submit"]').click();
		await flush();
		expect(p.client.changeTerms).toHaveBeenCalledWith('t', CID, {
			terms_version: 4,
			milestones: [
				{ title: 'Sketches', amount: 1_000_000 },
				{ title: 'Final art', amount: 1_500_000 },
			],
		});
		off();
	});

	it('cancels a proposal, and on an active contract only asks to', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract({ status: 'active', activated_at: inH(-1) }));
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(POSTER);
		expect(q(root, '[data-ct-cancel]').textContent).toBe('Ask to cancel');
		client.cancel.mockImplementation(async () => {
			client.detail.mockResolvedValue({ contract: contract({ status: 'active', activated_at: inH(-1), poster_cancel_requested_at: inH(0) }), events: [] });
			return undefined;
		});
		q<HTMLButtonElement>(root, '[data-ct-cancel]').click();
		await flush();
		expect(client.cancel).toHaveBeenCalledWith('t', CID, 1);
		expect(shown(root, '[data-ct-cancel]')).toBe(false);
		expect(q(root, '[data-ct-none]').textContent).toContain('once the other party asks too');
		off();
	});

	it('shows the refusal and keeps the last state', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract());
		client.accept.mockRejectedValue(new RequestError('moved', 409, 'conflict'));
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(TAKER);
		q<HTMLButtonElement>(root, '[data-ct-accept]').click();
		await flush();
		expect(q(root, '[data-ct-msg]').textContent).toContain('nothing was done');
		expect(root.dataset['ctView']).toBe('ready');
		off();
	});

	it('says when the contract cannot load', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract());
		client.detail.mockRejectedValue(new Error('HTTP 404'));
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(STAFF);
		expect(root.dataset['ctView']).toBe('error');
		expect(q(root, '[data-ct-status-text]').textContent).toContain('HTTP 404');
		off();
	});
});

const LOST = new DOMException('The operation timed out.', 'TimeoutError');
const NO = new RequestError('the resource changed or is no longer available', 409, 'conflict');
const as = (c: Contract): ContractDetail => ({ contract: c, events: [] });
const text = (root: HTMLElement, sel = '[data-ct-msg]') => q(root, sel).textContent ?? '';
const press = async (root: HTMLElement, sel: string) => {
	q<HTMLButtonElement>(root, sel).click();
	await flush();
};
const go = (f: string) => `[data-ct-form="${f}"] button[type="submit"]`;
const setVal = (root: HTMLElement, sel: string, v: string) => {
	const el = q<HTMLInputElement>(root, sel);
	el.value = v;
	el.dispatchEvent(new Event('input', { bubbles: true }));
};
const keysOf = (fn: { mock: { calls: unknown[][] } }) => fn.mock.calls.map((c) => c.at(-1));

describe('a stale form', () => {
	beforeEach(() => {
		$staffPermissions.set(null);
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});
	const active = (over: Partial<Contract> = {}) => contract({ status: 'active', activated_at: inH(-1), ...over });
	const v2 = contract({
		terms_version: 2,
		total: 1_700_000,
		milestones: [
			{ seq: 1, title: 'Sketches', amount: 500_000, status: 'open' },
			{ seq: 2, title: 'Final art', amount: 1_000_000, status: 'open' },
			{ seq: 3, title: 'Source files', amount: 200_000, status: 'open' },
		],
	});
	const FEE = '[data-ct-form="terms"] [name="arbiter_fee"]';

	it('never sends terms filled from version 1 as version 2', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract());
		client.changeTerms.mockRejectedValue(NO);
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(POSTER);
		await press(root, '[data-ct-open="terms"]');
		setVal(root, FEE, '5');
		client.detail.mockResolvedValue(as(v2));
		await press(root, go('terms'));
		await press(root, go('terms'));
		for (const [, , body] of client.changeTerms.mock.calls as unknown as [string, string, { terms_version: number }][]) expect(body.terms_version).toBe(1);
		expect(shown(root, '[data-ct-form="terms"]')).toBe(false);
		expect(text(root)).toContain('filled from version 1 and the terms are now version 2');

		client.changeTerms.mockClear();
		await press(root, '[data-ct-open="terms"]');
		expect(root.querySelectorAll('[data-ct-ms-row]')).toHaveLength(3);
		setVal(root, FEE, '5');
		await press(root, go('terms'));
		expect(client.changeTerms).toHaveBeenCalledWith('t', CID, { terms_version: 2, arbiter_fee: 5 });
		off();
	});

	it('keeps sending version 1 while the later version cannot be read', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract());
		client.changeTerms.mockRejectedValue(LOST);
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(POSTER);
		await press(root, '[data-ct-open="terms"]');
		setVal(root, FEE, '5');
		client.detail.mockRejectedValue(LOST);
		await press(root, go('terms'));
		expect(text(root)).toContain('not known whether your new terms went through');
		expect(text(root)).toContain('latest state could not load');
		client.changeTerms.mockRejectedValue(NO);
		await press(root, go('terms'));
		expect(client.changeTerms.mock.calls).toHaveLength(2);
		expect(text(root)).toContain('your earlier try went through');
		off();
	});

	it('does not cancel an active contract on a press that meant the proposal, nor complete a cancel meant as asking', async () => {
		for (const [seen, now] of [
			[contract(), active()],
			[active(), active({ taker_cancel_requested_at: inH(0) })],
		]) {
			const root = detailPage();
			const { deps, client } = detailDeps(seen);
			const off = bindContractDetail(root, deps, async () => {});
			await signIn(POSTER);
			client.detail.mockResolvedValue(as(now));
			await press(root, '[data-ct-cancel]');
			expect(client.cancel).not.toHaveBeenCalled();
			expect(text(root)).toContain('nothing was done');
			await press(root, '[data-ct-cancel]');
			expect(client.cancel).toHaveBeenCalledTimes(1);
			off();
			$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
		}
	});

	it('does not give up a dispute on a press that meant the proposal', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract());
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(ARBITER);
		client.detail.mockResolvedValue(as(active({ status: 'disputed', dispute_opened_at: inH(-1), dispute_deadline: inH(100) })));
		await press(root, '[data-ct-decline]');
		expect(client.decline).not.toHaveBeenCalled();
		off();
	});

	it('sends the event the viewer pressed on, not one the check read', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(active());
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(POSTER);
		const event = { kind: 'milestone_submitted', actor_id: TAKER, actor_role: 'taker', terms_version: 1, at: inH(0) };
		client.detail.mockResolvedValue({ contract: active(), events: [{ ...event, event_id: 9 }] });
		await press(root, '[data-ct-cancel]');
		expect(client.cancel).toHaveBeenCalledWith('t', CID, 1);
		off();
	});

	it('sends no cancel when the contract cannot be checked first', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(active());
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(POSTER);
		client.detail.mockRejectedValue(LOST);
		await press(root, '[data-ct-cancel]');
		expect(client.cancel).not.toHaveBeenCalled();
		expect(text(root)).toContain('nothing was sent');
		off();
	});

	it('starts each decision with an empty reason, and drops every form when another person signs in', async () => {
		const root = detailPage();
		const c = active({ status: 'disputed', dispute_opened_at: inH(-1), dispute_deadline: inH(100) });
		const off = bindContractDetail(root, detailDeps(c).deps, async () => {});
		await signIn(ARBITER);
		const why = q<HTMLTextAreaElement>(root, '[data-ct-form="decide"] textarea');
		await press(root, '[data-ct-decide="1"]');
		why.value = 'About the sketches';
		await press(root, '[data-ct-decide="2"]');
		expect(why.value).toBe('');
		why.value = 'About the final art';
		await signIn(POSTER);
		await signIn(ARBITER);
		expect(shown(root, '[data-ct-form="decide"]')).toBe(false);
		expect(why.value).toBe('');
		off();
	});

	it('shows one person nothing that was read for another', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract());
		let late = (_: ContractDetail) => {};
		client.detail.mockImplementationOnce(() => new Promise((r) => (late = r)));
		client.detail.mockRejectedValue(new RequestError('HTTP 404', 404));
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(POSTER);
		await signIn(STAFF);
		late(as(contract()));
		await flush();
		expect(root.dataset['ctView']).toBe('error');
		off();
	});
});

describe('a repeated press or retry', () => {
	beforeEach(() => {
		$staffPermissions.set(null);
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});
	const active = (over: Partial<Contract> = {}) => contract({ status: 'active', activated_at: inH(-1), ...over });
	const submitted = active({ milestones: [{ seq: 1, title: 'A', amount: 2_000_000, status: 'submitted' }] });
	const disputed = active({ status: 'disputed', dispute_opened_at: inH(-1), dispute_deadline: inH(100) });

	it('accepts and releases again under the same key, and says the outcome is not known', async () => {
		for (const [c, sel, step] of [
			[contract(), '[data-ct-accept]', 'accept'],
			[submitted, '[data-ct-release="1"]', 'release'],
		] as const) {
			const root = detailPage();
			const { deps, client } = detailDeps(c);
			client[step].mockRejectedValue(LOST);
			const off = bindContractDetail(root, deps, async () => {});
			await signIn(POSTER);
			await press(root, sel);
			expect(text(root)).toContain('not known whether');
			expect(client.walletChanged).toHaveBeenCalledTimes(1);
			await press(root, sel);
			const [a, b] = keysOf(client[step]);
			expect(a).toMatch(/^[0-9a-f-]{36}$/);
			expect(b).toBe(a);
			off();
			$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
		}
	});

	it('gives the next account its own key, and none of the last one’s errors', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract());
		client.accept.mockRejectedValue(LOST);
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(POSTER);
		await press(root, '[data-ct-accept]');
		await signIn(TAKER);
		await press(root, '[data-ct-accept]');
		const [a, b] = keysOf(client.accept);
		expect(b).not.toBe(a);
		client.detail.mockRejectedValueOnce(new RequestError('HTTP 404', 404));
		await signIn(STAFF);
		expect(root.dataset['ctView']).toBe('error');
		client.detail.mockImplementation(() => new Promise(() => {}));
		await signIn(POSTER);
		expect(root.dataset['ctView']).toBe('loading');
		off();
	});

	it('decides again under the same key, and a different split under another', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(disputed);
		client.decide.mockRejectedValue(new RequestError('request timed out', 408));
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(ARBITER);
		await press(root, '[data-ct-decide="1"]');
		q<HTMLTextAreaElement>(root, '[data-ct-form="decide"] textarea').value = 'Half done';
		setVal(root, '[name="to_taker"]', '500000');
		await press(root, go('decide'));
		expect(text(root)).toContain('not known whether your decision went through');
		await press(root, go('decide'));
		setVal(root, '[name="to_taker"]', '400000');
		await press(root, go('decide'));
		const [a, b, c] = keysOf(client.decide);
		expect(b).toBe(a);
		expect(c).not.toBe(a);
		off();
	});

	it.each([
		['submit', active(), TAKER, '[data-ct-submit="1"]'],
		['cancel', active(), TAKER, '[data-ct-cancel]'],
		['decline', disputed, ARBITER, '[data-ct-decline]'],
	] as const)('%s: a refused retry of a lost press does not say nothing was done', async (step, c, who, sel) => {
		const root = detailPage();
		const { deps, client } = detailDeps(c);
		client[step].mockRejectedValueOnce(LOST).mockRejectedValue(NO);
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(who);
		await press(root, sel);
		expect(text(root)).toContain('not known whether');
		await press(root, sel);
		expect(text(root)).toContain('your earlier try went through');
		off();
	});

	it('keeps a lost step over a sign-out for its own account, and not for another', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract());
		client.accept.mockRejectedValueOnce(LOST).mockRejectedValue(NO);
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(POSTER);
		await press(root, '[data-ct-accept]');
		await signOut();
		await signIn(POSTER);
		expect(q(root, '[data-ct-msg]').hidden).toBe(true);
		await press(root, '[data-ct-accept]');
		expect(text(root)).toContain('your earlier try went through');
		await signOut();
		await signIn(TAKER);
		await press(root, '[data-ct-accept]');
		expect(text(root)).not.toContain('earlier try');
		const [a, b, c] = keysOf(client.accept);
		expect(b).toBe(a);
		expect(c).not.toBe(a);
		off();
	});

	it('tells an arbiter who comes back that a lost stepping down was done, and nobody else', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract());
		client.decline.mockRejectedValue(LOST);
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(ARBITER);
		await press(root, '[data-ct-decline]');
		client.detail.mockRejectedValue(new RequestError('HTTP 404', 404));
		await signOut();
		await signIn(ARBITER);
		expect(text(root, '[data-ct-status-text]')).toContain('You stepped down');
		await signIn(STAFF);
		expect(text(root, '[data-ct-status-text]')).not.toContain('You stepped down');
		off();
	});

	it('a lost dispute is called unknown, and its refused retry may be the first going through', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(active());
		client.dispute.mockRejectedValueOnce(LOST).mockRejectedValue(NO);
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(TAKER);
		await press(root, '[data-ct-open="dispute"]');
		q<HTMLTextAreaElement>(root, '[data-ct-form="dispute"] textarea').value = 'Never delivered';
		await press(root, go('dispute'));
		expect(text(root)).toContain('not known whether your dispute went through');
		await press(root, go('dispute'));
		expect(text(root)).toContain('your earlier try went through');
		off();
	});

	it('an arbiter whose stepping down was lost but done is told so', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(contract());
		client.decline.mockImplementation(async () => {
			client.detail.mockRejectedValue(new RequestError('HTTP 404', 404));
			throw LOST;
		});
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(ARBITER);
		await press(root, '[data-ct-decline]');
		expect(text(root, '[data-ct-status-text]')).toContain('You stepped down');
		off();
	});

	it('stays busy until the new state is read, and keeps the result when it cannot be', async () => {
		const root = detailPage();
		const { deps, client } = detailDeps(disputed);
		const off = bindContractDetail(root, deps, async () => {});
		await signIn(ARBITER);
		await press(root, '[data-ct-decide="1"]');
		q<HTMLTextAreaElement>(root, '[data-ct-form="decide"] textarea').value = 'Done';
		setVal(root, '[name="to_taker"]', '0');
		let fail = (_: unknown) => {};
		client.detail.mockImplementation(() => new Promise((_, r) => (fail = r)));
		const form = q<HTMLFormElement>(root, '[data-ct-form="decide"]');
		const submit = () => form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
		submit();
		await flush();
		submit();
		await flush();
		expect(client.decide).toHaveBeenCalledTimes(1);
		fail(LOST);
		await flush();
		expect(text(root)).toBe('Milestone 1 decided. The latest state could not load; showing what was last read.');
		off();
	});
});

describe('a figure is what will be sent', () => {
	beforeEach(() => {
		$staffPermissions.set(null);
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it.each([
		['credits', 'Total 2,000,000 credits ($2.00).'],
		['khash', 'Total 2,000,000 KHash.'],
	] as const)('repaints the total whenever the form is filled, in %s', async (currency, want) => {
		const root = detailPage();
		const off = bindContractDetail(root, detailDeps(contract({ currency })).deps, async () => {});
		await signIn(POSTER);
		await press(root, '[data-ct-open="terms"]');
		expect(text(root, '[data-ct-total]')).toContain(want);
		setVal(root, '[name="ms_amount"]', '9000000');
		expect(text(root, '[data-ct-total]')).toContain('Total 10,000,000');
		await press(root, '[data-ct-close]');
		await press(root, '[data-ct-open="terms"]');
		expect(text(root, '[data-ct-total]')).toContain(want);
		off();
	});

	it('shows no total that leaves out an amount it cannot read', async () => {
		const root = detailPage();
		const off = bindContractDetail(root, detailDeps(contract()).deps, async () => {});
		await signIn(POSTER);
		await press(root, '[data-ct-open="terms"]');
		setVal(root, '[name="ms_amount"]', '1.5');
		expect(text(root, '[data-ct-total]')).toBe('Every amount is a whole number above zero.');
		off();
	});

	it('names the split before a decision is sent, and the fee before a release', async () => {
		const confirm = vi.fn((_: string) => false);
		let root = detailPage();
		const a = detailDeps(contract({ status: 'disputed', activated_at: inH(-2), dispute_opened_at: inH(-1), dispute_deadline: inH(100) }));
		let off = bindContractDetail(root, { ...a.deps, confirm }, async () => {});
		await signIn(ARBITER);
		await press(root, '[data-ct-decide="1"]');
		q<HTMLTextAreaElement>(root, '[data-ct-form="decide"] textarea').value = 'Half done';
		setVal(root, '[name="to_taker"]', '250,000');
		await press(root, go('decide'));
		expect(confirm).toHaveBeenCalledWith(
			'Decide milestone 1? 250,000 credits ($0.25) goes to the taker, less the marketplace fee, and 750,000 credits ($0.75) back to the poster. This cannot be undone.',
		);
		expect(a.client.decide).not.toHaveBeenCalled();
		off();

		root = detailPage();
		const p = detailDeps(contract({ status: 'active', activated_at: inH(-1), milestones: [{ seq: 1, title: 'A', amount: 2_000_000, status: 'submitted' }] }));
		off = bindContractDetail(root, { ...p.deps, confirm }, async () => {});
		await signIn(POSTER);
		await press(root, '[data-ct-release="1"]');
		expect(confirm).toHaveBeenLastCalledWith(expect.stringContaining('less the marketplace fee'));
		off();
	});
});

function listPage(): HTMLElement {
	document.body.innerHTML = `
	<div data-contract-list data-ct-view="loading">
		<div data-ct-only="unauthenticated" hidden></div>
		<section data-ct-only="loading ready">
			<button data-ct-role="" aria-pressed="true"></button><button data-ct-role="arbiter"></button>
			<button data-ct-status="" aria-pressed="true"></button><button data-ct-status="disputed"></button>
			<p data-ct-error hidden><span data-ct-error-text></span><button data-ct-retry></button></p>
			<ul data-ct-rows data-sk></ul>
			<div data-ct-empty hidden><p data-ct-empty-text></p></div>
			<div data-ct-more-cell hidden><button data-ct-more></button></div>
		</section>
	</div>`;
	return document.querySelector('[data-contract-list]')!;
}

describe('bindContractList', () => {
	beforeEach(() => {
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('lists the viewer’s contracts and filters by role and status', async () => {
		const root = listPage();
		const list = vi.fn(async () => [contract()]);
		const replace = vi.fn();
		const deps: ListDeps = { client: { token: async () => 't', list }, search: () => '?status=active', replace };
		const off = bindContractList(root, deps, async () => {});
		await signIn(TAKER);
		expect(list).toHaveBeenLastCalledWith('t', { role: null, status: 'active', limit: 25, after: undefined });
		expect(q(root, '[data-ct-rows]').querySelectorAll('li')).toHaveLength(1);
		expect(q(root, '[data-ct-rows]').textContent).toContain('You are the taker');

		list.mockResolvedValue([]);
		q<HTMLButtonElement>(root, '[data-ct-role="arbiter"]').click();
		await flush();
		expect(list).toHaveBeenLastCalledWith('t', { role: 'arbiter', status: 'active', limit: 25, after: undefined });
		expect(replace).toHaveBeenLastCalledWith('?role=arbiter&status=active');
		expect(q(root, '[data-ct-role="arbiter"]').getAttribute('aria-pressed')).toBe('true');
		expect(shown(root, '[data-ct-empty]')).toBe(true);
		expect(q(root, '[data-ct-empty-text]').textContent).toBe('No active contracts as arbiter.');
		off();
	});

	it('pages older contracts from the last row', async () => {
		const root = listPage();
		const page = Array.from({ length: 25 }, (_, i) => contract({ contract_id: `c${i}`, created_at: inH(-i) }));
		const list = vi.fn(async () => page);
		const off = bindContractList(root, { client: { token: async () => 't', list }, search: () => '', replace: vi.fn() }, async () => {});
		await signIn(POSTER);
		expect(shown(root, '[data-ct-more-cell]')).toBe(true);
		list.mockResolvedValue([contract({ contract_id: 'old' })]);
		q<HTMLButtonElement>(root, '[data-ct-more]').click();
		await flush();
		expect(list).toHaveBeenLastCalledWith('t', { role: null, status: null, limit: 25, after: page[24] });
		expect(q(root, '[data-ct-rows]').querySelectorAll('li')).toHaveLength(26);
		expect(shown(root, '[data-ct-more-cell]')).toBe(false);
		off();
	});

	it('asks a visitor to sign in', async () => {
		const root = listPage();
		const list = vi.fn(async () => []);
		const off = bindContractList(root, { client: { token: async () => 't', list }, search: () => '', replace: vi.fn() }, async () => {});
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['ctView']).toBe('unauthenticated');
		expect(list).not.toHaveBeenCalled();
		off();
	});
});

function proposePage(): HTMLElement {
	document.body.innerHTML = `
	<div data-contract-propose data-ct-view="loading">
		<div data-ct-only="unauthenticated" hidden></div>
		<form data-ct-propose-form data-ct-only="loading ready">
			<select name="as_role"><option value="poster">p</option><option value="taker">t</option></select>
			<select name="currency"><option value="credits" selected>c</option><option value="khash">k</option></select>
			<input name="counterparty" />
			${TERMS}
			<p data-ct-msg hidden></p>
			<button type="submit" data-ct-propose></button>
		</form>
	</div>`;
	return document.querySelector('[data-contract-propose]')!;
}

describe('bindContractPropose', () => {
	beforeEach(() => {
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	function setup(search = '') {
		const root = proposePage();
		const propose = vi.fn(async () => CID);
		const go = vi.fn();
		const deps: ProposeDeps = { client: { token: async () => 't', propose }, now: () => NOW, search: () => search, go };
		const off = bindContractPropose(root, deps, async () => {});
		return { root, propose, go, off };
	}

	it('fills the people from the address and adds a milestone row', async () => {
		const { root, off } = setup(`?counterparty=${TAKER}&arbiter=${ARBITER}`);
		await signIn(POSTER);
		expect(q<HTMLInputElement>(root, '[name="counterparty"]').value).toBe(TAKER);
		expect(q<HTMLInputElement>(root, '[name="arbiter"]').value).toBe(ARBITER);
		expect(root.querySelectorAll('[data-ct-ms-row]')).toHaveLength(1);
		q<HTMLButtonElement>(root, '[data-ct-ms-add]').click();
		expect(root.querySelectorAll('[data-ct-ms-row]')).toHaveLength(2);
		off();
	});

	it('proposes in credits with the dollar total shown, then opens the contract', async () => {
		const { root, propose, go, off } = setup(`?counterparty=${TAKER}&arbiter=${ARBITER}`);
		await signIn(POSTER);
		q<HTMLInputElement>(root, '[name="ms_title"]').value = 'Logo';
		const amt = q<HTMLInputElement>(root, '[name="ms_amount"]');
		amt.value = '5000000';
		amt.dispatchEvent(new Event('input', { bubbles: true }));
		expect(q(root, '[data-ct-total]').textContent).toContain('5,000,000 credits ($5.00)');
		q<HTMLButtonElement>(root, '[data-ct-propose]').click();
		await flush();
		expect(propose).toHaveBeenCalledWith('t', {
			as_role: 'poster',
			counterparty_id: TAKER,
			arbiter_id: ARBITER,
			currency: 'credits',
			milestones: [{ title: 'Logo', amount: 5_000_000 }],
			arbiter_fee: 0,
		}, expect.any(String));
		expect(go).toHaveBeenCalledWith(`/market/contracts/view/?id=${CID}`);
		off();
	});

	async function filled() {
		const s = setup(`?counterparty=${TAKER}&arbiter=${ARBITER}`);
		await signIn(POSTER);
		q<HTMLInputElement>(s.root, '[name="ms_title"]').value = 'Logo';
		q<HTMLInputElement>(s.root, '[name="ms_amount"]').value = '10';
		return s;
	}

	it('proposes once however often it is pressed after success', async () => {
		const { root, propose, off } = await filled();
		await press(root, '[data-ct-propose]');
		await press(root, '[data-ct-propose]');
		q(root, '[data-ct-propose-form]').dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
		await flush();
		expect(propose).toHaveBeenCalledTimes(1);
		expect(q<HTMLButtonElement>(root, '[data-ct-propose]').disabled).toBe(true);
		off();
	});

	it('retries a lost proposal under its own key, even after other terms were tried', async () => {
		const { root, propose, go: opened, off } = await filled();
		propose.mockRejectedValue(LOST);
		await press(root, '[data-ct-propose]');
		expect(text(root)).toContain('not known whether your proposal went through');
		expect(q<HTMLButtonElement>(root, '[data-ct-propose]').disabled).toBe(false);
		q<HTMLInputElement>(root, '[name="ms_amount"]').value = '20';
		await press(root, '[data-ct-propose]');
		q<HTMLInputElement>(root, '[name="ms_amount"]').value = '10';
		propose.mockResolvedValue(CID);
		await press(root, '[data-ct-propose]');
		const [a, b, c] = keysOf(propose);
		expect(a).toMatch(/^[0-9a-f-]{36}$/);
		expect(b).not.toBe(a);
		expect(c).toBe(a);
		expect(opened).toHaveBeenCalledTimes(1);
		off();
	});

	it('can propose again, as another contract, once the browser comes back to the page', async () => {
		const { root, propose, off } = await filled();
		await press(root, '[data-ct-propose]');
		window.dispatchEvent(Object.assign(new Event('pageshow'), { persisted: true }));
		expect(text(root)).toContain('makes another one');
		await press(root, '[data-ct-propose]');
		const [a, b] = keysOf(propose);
		expect(b).not.toBe(a);
		off();
	});

	it('refuses a proposal naming yourself', async () => {
		const { root, propose, off } = setup(`?counterparty=${POSTER}&arbiter=${ARBITER}`);
		await signIn(POSTER);
		q<HTMLInputElement>(root, '[name="ms_title"]').value = 'Logo';
		q<HTMLInputElement>(root, '[name="ms_amount"]').value = '10';
		q<HTMLButtonElement>(root, '[data-ct-propose]').click();
		await flush();
		expect(propose).not.toHaveBeenCalled();
		expect(q(root, '[data-ct-msg]').textContent).toContain('three different people');
		off();
	});

	it('leaves the next account no terms, message or key of the last one', async () => {
		const { root, propose, off } = await filled();
		propose.mockRejectedValue(LOST);
		await press(root, '[data-ct-ms-add]');
		await press(root, '[data-ct-propose]');
		expect(text(root)).toContain('not known whether');
		await signIn(STAFF);
		expect(text(root)).toBe('');
		expect(root.querySelectorAll('[data-ct-ms-row]')).toHaveLength(1);
		expect(q<HTMLInputElement>(root, '[name="ms_title"]').value).toBe('');
		expect(q<HTMLInputElement>(root, '[name="ms_amount"]').value).toBe('');
		expect(q<HTMLInputElement>(root, '[name="counterparty"]').value).toBe(TAKER);
		q<HTMLInputElement>(root, '[name="ms_title"]').value = 'Logo';
		q<HTMLInputElement>(root, '[name="ms_amount"]').value = '10';
		await press(root, '[data-ct-propose]');
		const [a, b] = keysOf(propose);
		expect(b).not.toBe(a);
		off();
	});

	it('repeats a lost proposal under its own key after its account signed out and in', async () => {
		const { root, propose, off } = await filled();
		propose.mockRejectedValue(LOST);
		await press(root, '[data-ct-propose]');
		await signOut();
		await signIn(POSTER);
		expect(text(root)).toBe('');
		q<HTMLInputElement>(root, '[name="ms_title"]').value = 'Logo';
		q<HTMLInputElement>(root, '[name="ms_amount"]').value = '10';
		await press(root, '[data-ct-propose]');
		expect(propose.mock.calls[1]).toEqual(propose.mock.calls[0]);
		off();
	});

	it('does not open the contract of an account that has left', async () => {
		const { root, propose, go: opened, off } = await filled();
		let give!: (id: string) => void;
		propose.mockImplementation(() => new Promise<string>((r) => (give = r)));
		await press(root, '[data-ct-propose]');
		await signIn(STAFF);
		give(CID);
		await flush();
		expect(opened).not.toHaveBeenCalled();
		expect(text(root)).toBe('');
		expect(q<HTMLButtonElement>(root, '[data-ct-propose]').disabled).toBe(false);
		off();
	});

	it('proposes nothing at an amount of 1,5', async () => {
		const { root, propose, off } = await filled();
		q<HTMLInputElement>(root, '[name="ms_amount"]').value = '1,5';
		await press(root, '[data-ct-propose]');
		expect(propose).not.toHaveBeenCalled();
		off();
	});
});
