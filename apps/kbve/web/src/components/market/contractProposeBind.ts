import { $auth } from '@kbve/droid/state/auth';
import { initSupa } from '@/lib/supa';
import { finder, setText } from '../dashboard/binder';
import { RequestError } from '../dashboard/sessionFetch';
import { contractClient, type ContractClient } from './contractClient';
import { bindTerms, fillTerms, readTerms } from './contractTermsForm';
import { contractHref, isUuid, parseProposal, refusal } from './contractView';
import { heldKeys, notSent } from './sendOnce';

type View = 'loading' | 'unauthenticated' | 'ready';

export interface ProposeDeps {
	client: Pick<ContractClient, 'token' | 'propose'>;
	now: () => number;
	search: () => string;
	go: (href: string) => void;
}

const liveDeps: ProposeDeps = {
	client: contractClient,
	now: () => Date.now(),
	search: () => window.location.search,
	go: (href) => window.location.assign(href),
};

export function bindContractPropose(root: HTMLElement, deps: ProposeDeps = liveDeps, boot: () => Promise<void> = initSupa): () => void {
	const $ = finder(root);
	const form = $<HTMLFormElement>('[data-ct-propose-form]');
	const val = (name: string) => form?.querySelector<HTMLInputElement | HTMLSelectElement>(`[name="${name}"]`)?.value ?? '';

	let me: string | null = null;
	const keys = heldKeys();
	let busy = false;
	let left = false;
	let disposed = false;

	const q = new URLSearchParams(deps.search());
	const fillPeople = () => {
		for (const name of ['counterparty', 'arbiter']) {
			const v = q.get(name) ?? '';
			const el = form?.querySelector<HTMLInputElement>(`[name="${name}"]`);
			if (el && isUuid(v)) el.value = v;
		}
	};
	fillPeople();

	const setView = (v: View) => {
		root.dataset['ctView'] = v;
		for (const el of root.querySelectorAll<HTMLElement>('[data-ct-only]')) el.hidden = !el.dataset['ctOnly']!.split(' ').includes(v);
	};

	const say = (text: string | null, tone: 'ok' | 'crit' = 'crit') => {
		const note = $<HTMLElement>('[data-ct-msg]');
		if (!note) return;
		note.hidden = !text;
		setText(note, text ?? '');
		if (text) note.dataset['tone'] = tone;
	};

	const setBusy = (on: boolean) => {
		busy = on;
		const b = $<HTMLButtonElement>('[data-ct-propose]');
		if (b) {
			b.disabled = on || !me;
			setText(b, on ? 'Proposing…' : 'Propose');
		}
	};

	const onSubmit = async (e: SubmitEvent) => {
		e.preventDefault();
		if (busy || !form) return;
		if (!me) return say('Sign in to propose a contract.');
		const p = parseProposal(
			{ ...readTerms(form), asRole: val('as_role'), counterparty: val('counterparty'), arbiter: val('arbiter'), currency: val('currency') },
			me,
			deps.now(),
		);
		if (!p.ok) return say(p.error);
		say(null);
		setBusy(true);
		const who = me;
		try {
			const token = await deps.client.token();
			if (!token) throw new RequestError('Your session has ended; sign in again.', 401);
			if (me !== who) throw notSent('Another account signed in, so nothing was sent.');
			const id = await deps.client.propose(token, p.value, keys.of(p.value));
			if (disposed) return;
			if (me !== who) return setBusy(false);
			keys.drop(p.value);
			left = true;
			say('Proposed. Opening the contract…', 'ok');
			deps.go(contractHref(id));
			// Still busy: the browser is leaving, and a second press would be a second contract.
			return;
		} catch (err) {
			if (disposed) return;
			if (me === who) say(refusal(err, 'propose', null, null, deps.now()));
		}
		setBusy(false);
	};

	const onShow = (e: PageTransitionEvent) => {
		if (!e.persisted || !left) return;
		left = false;
		say('That contract was proposed. Proposing again makes another one.', 'ok');
		setBusy(false);
	};

	const offTerms = form ? bindTerms(form, () => val('currency')) : () => {};
	const submit = (e: SubmitEvent) => void onSubmit(e);
	form?.addEventListener('submit', submit);
	window.addEventListener('pageshow', onShow);

	const applyAuth = () => {
		const { tone, id: who } = $auth.get();
		if (tone === 'loading') return;
		const next = tone === 'auth' && who ? who : null;
		if (me !== null && me !== next) {
			form?.reset();
			if (form) fillTerms(form, val('currency'), { milestones: [], arbiter_fee: 0 });
			fillPeople();
			say(null);
			if (left) busy = left = false;
		}
		keys.owner(next);
		me = next;
		if (!me) document.documentElement.removeAttribute('data-session-hint');
		setView(me ? 'ready' : 'unauthenticated');
		setBusy(busy);
	};

	setBusy(false);
	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	return () => {
		disposed = true;
		form?.removeEventListener('submit', submit);
		window.removeEventListener('pageshow', onShow);
		offTerms();
		off?.();
	};
}
