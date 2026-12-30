import { $auth, AuthFlags, hasAuthFlag } from '@kbve/droid/state/auth';
import { $staffPermissions } from '@kbve/droid/state/staff';
import { initSupa } from '@/lib/supa';
import { finder, setHtml, setRows, setText } from '../dashboard/binder';
import { RequestError } from '../dashboard/sessionFetch';
import { contractClient, type Contract, type ContractClient, type ContractDetail } from './contractClient';
import { bindTerms, fillTerms, readTerms } from './contractTermsForm';
import {
	actions,
	anyAction,
	cancelAsker,
	eventHtml,
	formatAmount,
	heroHtml,
	loadFailure,
	milestonesHtml,
	nextStep,
	parseDecision,
	parties,
	partyHtml,
	readContractId,
	refusal,
	roleOf,
	termsChange,
	timeline,
	unsettled,
	type Actions,
	type ContractStep,
} from './contractView';
import { heldKeys, notSent, outcomeUnknown } from './sendOnce';

type View = 'loading' | 'unauthenticated' | 'missing' | 'error' | 'ready';
type Form = 'terms' | 'dispute' | 'decide';

export interface DetailDeps {
	client: Pick<
		ContractClient,
		'token' | 'detail' | 'changeTerms' | 'accept' | 'submit' | 'release' | 'dispute' | 'decide' | 'decline' | 'cancel' | 'walletChanged'
	>;
	now: () => number;
	search: () => string;
	confirm: (text: string) => boolean;
}

const STALE = 'The latest state could not load; showing what was last read.';
const STEPPED_DOWN = 'You stepped down, so this contract is no longer yours to read. Its parties name another arbiter.';

interface Act {
	step: ContractStep;
	/** The milestone or terms version it is about. */
	on?: number;
	run: (token: string, cid: string) => Promise<unknown>;
	done: string;
	/** Moves money of the viewer's. */
	moves?: boolean;
	/** For a step the wallet does not tie to a state: whether it still means what the viewer confirmed. */
	still?: (c: Contract) => boolean;
}

const liveDeps: DetailDeps = {
	client: contractClient,
	now: () => Date.now(),
	search: () => window.location.search,
	confirm: (t) => window.confirm(t),
};

export function bindContractDetail(root: HTMLElement, deps: DetailDeps = liveDeps, boot: () => Promise<void> = initSupa): () => void {
	const $ = finder(root);
	const id = readContractId(deps.search());
	const form = (f: Form) => $<HTMLFormElement>(`[data-ct-form="${f}"]`);

	let me: string | null = null;
	let authKnown = false;
	let data: ContractDetail | null = null;
	let err: string | null = null;
	let busy = false;
	let open: Form | null = null;
	/** The contract the terms form was filled from. */
	let basis: Contract | null = null;
	const keys = heldKeys<Contract['status']>();
	let steppedDown = false;
	let decideSeq: number | null = null;
	let msg: { text: string; tone: 'ok' | 'crit' } | null = null;
	let disposed = false;

	const setView = (v: View) => {
		root.dataset['ctView'] = v;
		for (const el of root.querySelectorAll<HTMLElement>('[data-ct-only]'))
			// contract.css shows the sign-in card or not until the session is known.
			if (v !== 'loading' || el.dataset['ctOnly'] !== 'unauthenticated') el.hidden = !el.dataset['ctOnly']!.split(' ').includes(v);
	};
	const show = (el: HTMLElement | null, on: boolean) => {
		if (el) el.hidden = !on;
	};
	const staffPerms = () => {
		const held = $staffPermissions.get();
		return held && held.user_id === me && hasAuthFlag($auth.get().flags, AuthFlags.STAFF) ? held.bitmask : 0;
	};
	const can = () => actions(data!.contract, me, deps.now(), staffPerms());
	const currency = () => data?.contract.currency ?? 'credits';

	const paintActs = (a: Actions) => {
		show($('[data-ct-accept]'), a.accept);
		show($('[data-ct-open="terms"]'), a.changeTerms);
		show($('[data-ct-open="dispute"]'), a.dispute);
		show($('[data-ct-decline]'), a.decline);
		show($('[data-ct-cancel]'), a.cancel);
		const rowActs = a.submit.length + a.release.length + a.decide.length > 0;
		const none = a.cancelAsked
			? 'You asked to cancel. It cancels once the other party asks too.'
			: !anyAction(a)
				? 'Nothing for you to do right now.'
				: rowActs && !(a.accept || a.changeTerms || a.dispute || a.decline || a.cancel)
				? 'Your steps are on the milestones above.'
				: '';
		const p = $<HTMLElement>('[data-ct-none]');
		setText(p, none);
		show(p, Boolean(none));
		setText($('[data-ct-cancel]'), data?.contract.status === 'active' && !cancelAsker(data.contract) ? 'Ask to cancel' : 'Cancel contract');
		for (const b of root.querySelectorAll<HTMLButtonElement>('[data-ct-acts] button, [data-ct-ms] button, [data-ct-form] button[type="submit"]'))
			b.disabled = busy;
		if (open === 'terms' && !a.changeTerms) open = null;
		if (open === 'dispute' && !a.dispute) open = null;
		if (open === 'decide' && (decideSeq === null || !a.decide.includes(decideSeq))) open = null;
		for (const f of ['terms', 'dispute', 'decide'] as const) show(form(f), open === f);
	};

	const paint = () => {
		if (id === null) return setView('missing');
		if (authKnown && !me) return setView('unauthenticated');
		if (!data) {
			setText($('[data-ct-status-text]'), err ?? 'Loading the contract…');
			return setView(err ? 'error' : 'loading');
		}
		setView('ready');
		const c = data.contract;
		const now = deps.now();
		const a = can();
		const hero = $('[data-ct-hero]');
		if (hero) setHtml(hero, heroHtml(c, a));
		setText($('[data-ct-next]'), nextStep(c, a, now));

		const ms = c.milestones ?? [];
		setText($('[data-ct-stat="total"]'), formatAmount(c.total, c.currency));
		setText($('[data-ct-stat-note="total"]'), c.currency === 'khash' ? 'KHash' : '$1 = 1,000,000 credits');
		setText($('[data-ct-stat="fee"]'), formatAmount(c.arbiter_fee, c.currency));
		setText($('[data-ct-stat-note="fee"]'), 'Paid only if the arbiter decides');
		setText($('[data-ct-stat="settled"]'), `${ms.filter((m) => !unsettled(m)).length} of ${ms.length}`);
		setText($('[data-ct-stat-note="settled"]'), c.activated_at ? `In escrow since ${new Date(c.activated_at).toLocaleDateString()}` : 'Nothing in escrow yet');
		setText($('[data-ct-stat="deadline"]'), c.deadline ? new Date(c.deadline).toLocaleDateString() : 'None');
		setText($('[data-ct-stat-note="deadline"]'), c.deadline ? new Date(c.deadline).toLocaleTimeString() : ' ');

		const list = $<HTMLElement>('[data-ct-ms]');
		if (list) {
			list.removeAttribute('data-sk');
			setRows(list, milestonesHtml(c, a));
		}
		for (const p of parties(c, data.events, me)) {
			const cell = $(`[data-ct-party="${p.role}"]`);
			if (cell) setHtml(cell, partyHtml(p, c));
		}
		const ev = $<HTMLElement>('[data-ct-events]');
		if (ev) {
			ev.removeAttribute('data-sk');
			setRows(ev, timeline(data.events).map((e) => eventHtml(e, me)).join(''));
		}

		paintActs(a);
		const note = $<HTMLElement>('[data-ct-msg]');
		if (note) {
			note.hidden = !msg;
			setText(note, msg?.text ?? '');
			if (msg) note.dataset['tone'] = msg.tone;
		}
	};

	const add = (text: string) => {
		msg = { text: msg ? `${msg.text} ${text}` : text, tone: 'crit' };
	};

	const load = async () => {
		const who = me;
		if (id === null || !who) return;
		try {
			const token = await deps.client.token();
			if (!token) throw new Error('Your session has ended; sign in again.');
			const d = await deps.client.detail(token, id);
			if (disposed || me !== who) return;
			data = d;
			err = null;
		} catch (e) {
			if (disposed || me !== who) return;
			const gone = e instanceof RequestError && e.status === 404;
			err = gone && (steppedDown || keys.unsure('decline:') === 'proposed') ? STEPPED_DOWN : loadFailure(e);
			if (gone) data = null;
			if (data) add(STALE);
		}
		const now = data?.contract.terms_version;
		if (open === 'terms' && basis && now !== undefined && now !== basis.terms_version) {
			open = null;
			add(`The form was filled from version ${basis.terms_version} and the terms are now version ${now}, so it was closed. Open it again to change these.`);
		}
	};
	const refresh = async () => {
		await load();
		if (!disposed) paint();
	};

	const act = async ({ step, on, run, done, moves, still }: Act) => {
		if (busy || !data) return;
		busy = true;
		msg = null;
		paint();
		const c = data.contract;
		const who = me;
		const what = `${step}:${on ?? ''}`;
		const retried = keys.unsure(what) !== undefined;
		try {
			const token = await deps.client.token();
			if (!token) throw new RequestError('Your session has ended; sign in again.', 401);
			if (still) {
				const cur = await deps.client.detail(token, c.contract_id).catch((e: unknown) => {
					if (e instanceof RequestError && e.status === 404) throw e;
					throw notSent('The contract could not be checked first, so nothing was sent. Try again.');
				});
				if (!still(cur.contract)) throw new RequestError('the contract moved', 409, 'conflict');
			}
			if (me !== who) throw notSent('Another account signed in, so nothing was sent.');
			keys.sending(what, c.status);
			await run(token, c.contract_id);
			if (me === who) keys.answered(what);
			if (moves) deps.client.walletChanged();
			msg = { text: done, tone: 'ok' };
			if (me === who) open = null;
			if (me === who && step === 'decline' && c.status === 'proposed') {
				steppedDown = true;
				data = null;
				err = STEPPED_DOWN;
			}
		} catch (e) {
			const lost = outcomeUnknown(e);
			const repeated = !lost && retried && e instanceof RequestError && [403, 404, 409].includes(e.status);
			const text = repeated
				? 'The wallet refused this one, which can mean that your earlier try went through. Check the contract below.'
				: refusal(e, step, c, roleOf(c, who), deps.now());
			msg = { text, tone: 'crit' };
			if (!lost && !retried) keys.answered(what);
			if (lost && me === who && moves) deps.client.walletChanged();
		}
		if (disposed) return;
		if (me !== who) msg = null;
		else if (data) await load();
		busy = false;
		if (!disposed) paint();
	};

	const openForm = (f: Form) => {
		open = f;
		msg = null;
		paint();
		form(f)?.querySelector<HTMLElement>('input, textarea')?.focus();
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		if (t.closest('[data-ct-retry]')) {
			err = null;
			paint();
			void refresh();
			return;
		}
		if (!data || busy) return;
		const c = data.contract;
		const seen = data.events.at(-1)?.event_id;
		const fmt = (n: number) => formatAmount(n, c.currency);
		const seqOf = (attr: string) => Number(t.closest<HTMLElement>(`[${attr}]`)?.getAttribute(attr));
		const ms = (seq: number) => c.milestones?.find((m) => m.seq === seq);

		if (t.closest('[data-ct-close]')) {
			open = null;
			return paint();
		}
		if (t.closest('[data-ct-accept]')) {
			const who = roleOf(c, me);
			const escrow = who === 'poster' ? ` If you are the last to accept, ${fmt(c.total + c.arbiter_fee)} moves from your wallet into escrow.` : '';
			if (!deps.confirm(`Accept version ${c.terms_version} of these terms?${escrow}`)) return;
			const key = keys.of(['accept', c.terms_version]);
			void act({
				step: 'accept',
				on: c.terms_version,
				run: (tk, cid) => deps.client.accept(tk, cid, c.terms_version, key),
				done: `You accepted version ${c.terms_version}.`,
				moves: who === 'poster',
			});
			return;
		}
		const opener = t.closest<HTMLElement>('[data-ct-open]');
		if (opener) {
			const f = opener.dataset['ctOpen'] as Form;
			if (f === 'terms') {
				const tf = form('terms');
				basis = c;
				if (tf) fillTerms(tf, c.currency, { milestones: c.milestones ?? [], arbiter_fee: c.arbiter_fee, deadline: c.deadline, arbiter_id: c.arbiter_id });
			}
			return openForm(f);
		}
		if (t.closest('[data-ct-decline]')) {
			const text =
				c.status === 'disputed'
					? 'Step down from this dispute? KBVE staff decide it instead, and you are not paid the fee.'
					: 'Decline to arbitrate this contract? The parties will need to name someone else.';
			if (!deps.confirm(text)) return;
			void act({ step: 'decline', run: (tk, cid) => deps.client.decline(tk, cid, seen), done: 'You declined.', still: (x) => x.status === c.status });
			return;
		}
		if (t.closest('[data-ct-cancel]')) {
			const asker = c.status === 'active' ? cancelAsker(c) : undefined;
			const text = asker
				? `Cancel this contract? The ${asker} already asked, so every unsettled milestone goes back to the poster now.`
				: c.status === 'active'
					? 'Ask to cancel? Once both parties ask, every unsettled milestone goes back to the poster.'
					: 'Cancel this proposal? Nothing has moved yet.';
			if (!deps.confirm(text)) return;
			void act({
				step: 'cancel',
				run: (tk, cid) => deps.client.cancel(tk, cid, seen),
				done: c.status === 'active' && !asker ? 'You asked to cancel.' : 'Contract cancelled.',
				moves: c.status === 'active',
				still: (x) => x.status === c.status && cancelAsker(x) === cancelAsker(c),
			});
			return;
		}
		const sub = seqOf('data-ct-submit');
		if (sub) {
			if (!deps.confirm(`Submit milestone ${sub} as done? The poster can then release it.`)) return;
			void act({ step: 'submit', on: sub, run: (tk, cid) => deps.client.submit(tk, cid, sub), done: `Milestone ${sub} submitted.` });
			return;
		}
		const rel = seqOf('data-ct-release');
		if (rel) {
			const m = ms(rel);
			if (!m || !deps.confirm(`Release ${fmt(m.amount)} for milestone ${rel} to the taker, less the marketplace fee? This cannot be undone.`)) return;
			const key = keys.of(['release', rel]);
			void act({ step: 'release', on: rel, run: (tk, cid) => deps.client.release(tk, cid, rel, key), done: `Milestone ${rel} released.`, moves: true });
			return;
		}
		const dec = seqOf('data-ct-decide');
		if (dec) {
			const m = ms(dec);
			if (!m) return;
			decideSeq = dec;
			const f = form('decide');
			if (f) {
				setText(f.querySelector('[data-ct-decide-what]'), `Milestone ${dec}, ${m.title}: ${fmt(m.amount)} in escrow.`);
				setText(f.querySelector('[data-ct-decide-note]'), `0 refunds it all to the poster; ${m.amount.toLocaleString('en-US')} releases it all to the taker, less the marketplace fee.`);
				const inp = f.querySelector<HTMLInputElement>('[name="to_taker"]');
				if (inp) inp.value = '';
				const why = f.querySelector<HTMLTextAreaElement>('[name="reason"]');
				if (why) why.value = '';
			}
			openForm('decide');
		}
	};

	const onSubmit = (e: SubmitEvent) => {
		const f = (e.target as Element).closest<HTMLFormElement>('[data-ct-form]');
		if (!f) return;
		e.preventDefault();
		if (!data || busy || open !== f.dataset['ctForm']) return;
		const c = data.contract;
		const reason = f.querySelector<HTMLTextAreaElement>('[name="reason"]')?.value.trim() ?? '';
		const fail = (text: string) => {
			msg = { text, tone: 'crit' };
			paint();
		};
		switch (f.dataset['ctForm'] as Form) {
			case 'terms': {
				const arbiter = f.querySelector<HTMLInputElement>('[name="arbiter"]')?.value ?? '';
				if (!basis) return;
				const from = basis;
				const p = termsChange(from, { ...readTerms(f), arbiter }, deps.now());
				if (!p.ok) return fail(p.error);
				void act({
					step: 'terms',
					on: from.terms_version,
					run: (tk, cid) => deps.client.changeTerms(tk, cid, p.value),
					done: 'New terms proposed. Every party accepts them again.',
				});
				return;
			}
			case 'dispute': {
				if (!reason) return fail('Say what went wrong; the arbiter reads it first.');
				void act({
					step: 'dispute',
					run: (tk, cid) => deps.client.dispute(tk, cid, reason),
					done: 'Dispute opened. The arbiter has seven days to decide.',
				});
				return;
			}
			case 'decide': {
				const m = c.milestones?.find((x) => x.seq === decideSeq);
				if (!m) return;
				const p = parseDecision(f.querySelector<HTMLInputElement>('[name="to_taker"]')?.value ?? '', m);
				if (!p.ok) return fail(p.error);
				if (!reason) return fail('Give the parties a reason.');
				const seq = m.seq;
				const text = `Decide milestone ${seq}? ${formatAmount(p.value, c.currency)} goes to the taker, less the marketplace fee, and ${formatAmount(m.amount - p.value, c.currency)} back to the poster. This cannot be undone.`;
				if (!deps.confirm(text)) return;
				const key = keys.of(['decide', seq, p.value, reason]);
				void act({
					step: 'decide',
					on: seq,
					run: (tk, cid) => deps.client.decide(tk, cid, seq, p.value, reason, key),
					done: `Milestone ${seq} decided.`,
					moves: true,
				});
			}
		}
	};

	const termsForm = form('terms');
	const offTerms = termsForm ? bindTerms(termsForm, currency) : () => {};

	const applyAuth = () => {
		const { tone, id: who } = $auth.get();
		if (tone === 'loading') return;
		authKnown = true;
		const next = tone === 'auth' && who ? who : null;
		if (next === me) return paint();
		me = next;
		keys.owner(next);
		data = null;
		err = null;
		open = null;
		basis = null;
		msg = null;
		steppedDown = false;
		for (const f of ['terms', 'dispute', 'decide'] as const) form(f)?.reset();
		paint();
		void refresh();
	};

	root.addEventListener('click', onClick);
	root.addEventListener('submit', onSubmit);
	paint();

	let off: (() => void) | null = null;
	const offStaff = $staffPermissions.listen(() => paint());
	if (id !== null)
		void boot()
			.catch(() => {})
			.then(() => {
				if (!disposed) off = $auth.subscribe(applyAuth);
			});

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		root.removeEventListener('submit', onSubmit);
		offTerms();
		offStaff();
		off?.();
	};
}
