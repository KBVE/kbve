import { $auth } from '@kbve/droid/state/auth';
import { initSupa } from '@/lib/supa';
import { finder, setRows, setText } from '../dashboard/binder';
import { contractClient, type Contract, type ContractClient, type ContractRole, type ContractStatus } from './contractClient';
import { emptyText, filterSearch, listRowHtml, readFilter, type ListFilter } from './contractView';

type View = 'loading' | 'unauthenticated' | 'ready';

const PAGE = 25;

export interface ListDeps {
	client: Pick<ContractClient, 'token' | 'list'>;
	search: () => string;
	/** Keeps the filter in the address so a reload or a shared link shows the same rows. */
	replace: (search: string) => void;
}

const liveDeps: ListDeps = {
	client: contractClient,
	search: () => window.location.search,
	replace: (s) => history.replaceState(history.state, '', `${window.location.pathname}${s}`),
};

export function bindContractList(root: HTMLElement, deps: ListDeps = liveDeps, boot: () => Promise<void> = initSupa): () => void {
	const $ = finder(root);

	let me: string | null = null;
	let filter: ListFilter = readFilter(deps.search());
	let rows: Contract[] | null = null;
	let more = false;
	let err: string | null = null;
	let gen = 0;
	let disposed = false;

	const setView = (v: View) => {
		root.dataset['ctView'] = v;
		for (const el of root.querySelectorAll<HTMLElement>('[data-ct-only]')) el.hidden = !el.dataset['ctOnly']!.split(' ').includes(v);
	};

	const paint = () => {
		for (const b of root.querySelectorAll<HTMLElement>('[data-ct-role]'))
			b.setAttribute('aria-pressed', String((b.dataset['ctRole'] || null) === filter.role));
		for (const b of root.querySelectorAll<HTMLElement>('[data-ct-status]'))
			b.setAttribute('aria-pressed', String((b.dataset['ctStatus'] || null) === filter.status));
		const failed = $<HTMLElement>('[data-ct-error]');
		if (failed) failed.hidden = !err;
		setText($('[data-ct-error-text]'), err ? `Your contracts could not load (${err}).` : '');
		const list = $<HTMLElement>('[data-ct-rows]');
		const empty = $<HTMLElement>('[data-ct-empty]');
		list?.toggleAttribute('data-sk', rows === null && !err);
		if (list) setRows(list, (rows ?? []).map((c) => listRowHtml(c, me)).join(''));
		if (empty) empty.hidden = rows === null || rows.length > 0;
		setText($('[data-ct-empty-text]'), emptyText(filter));
		const moreCell = $<HTMLElement>('[data-ct-more-cell]');
		if (moreCell) moreCell.hidden = !more;
	};

	const load = async (append: boolean) => {
		if (!me) return;
		const mine = ++gen;
		err = null;
		if (!append) rows = null;
		paint();
		try {
			const token = await deps.client.token();
			if (!token) throw new Error('Your session has ended; sign in again.');
			const after = append && rows?.length ? rows[rows.length - 1] : undefined;
			const page = await deps.client.list(token, { role: filter.role, status: filter.status, limit: PAGE, after });
			if (disposed || mine !== gen) return;
			rows = append ? [...(rows ?? []), ...page] : page;
			more = page.length === PAGE;
		} catch (e) {
			if (disposed || mine !== gen) return;
			err = e instanceof Error ? e.message : 'failed';
			if (!append) rows = null;
		}
		paint();
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const role = t.closest<HTMLElement>('[data-ct-role]');
		const status = t.closest<HTMLElement>('[data-ct-status]');
		if (role || status) {
			filter = {
				role: role ? ((role.dataset['ctRole'] || null) as ContractRole | null) : filter.role,
				status: status ? ((status.dataset['ctStatus'] || null) as ContractStatus | null) : filter.status,
			};
			deps.replace(filterSearch(filter));
			more = false;
			void load(false);
			return;
		}
		if (t.closest('[data-ct-retry]')) void load(false);
		else if (t.closest('[data-ct-more]')) void load(true);
	};

	const applyAuth = () => {
		const { tone, id: who } = $auth.get();
		if (tone === 'loading') return;
		const next = tone === 'auth' && who ? who : null;
		if (!next) {
			me = null;
			rows = null;
			document.documentElement.removeAttribute('data-session-hint');
			return setView('unauthenticated');
		}
		setView('ready');
		if (next === me) return;
		me = next;
		void load(false);
	};

	root.addEventListener('click', onClick);
	paint();

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		off?.();
	};
}
