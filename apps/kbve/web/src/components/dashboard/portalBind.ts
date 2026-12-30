export const RECENT_KEY = 'cache:portal:recent';
const RECENT_MAX = 5;

const readRecent = (): string[] => {
	try {
		const v = JSON.parse(localStorage.getItem(RECENT_KEY) || '[]');
		return Array.isArray(v) ? v.filter((x) => typeof x === 'string') : [];
	} catch {
		return [];
	}
};

export function pushRecent(list: readonly string[], href: string): string[] {
	return [href, ...list.filter((h) => h !== href)].slice(0, RECENT_MAX);
}

export function matches(text: string, query: string): boolean {
	const words = query.toLowerCase().split(/\s+/).filter(Boolean);
	return words.every((w) => text.includes(w));
}

export function bindPortal(root: HTMLElement): () => void {
	const input = root.querySelector<HTMLInputElement>('[data-pt-find]');
	const status = root.querySelector<HTMLElement>('[data-pt-status]');
	const none = root.querySelector<HTMLElement>('[data-pt-none]');
	const groups = Array.from(root.querySelectorAll<HTMLElement>('[data-pt-group]'));

	const links = new Map<string, HTMLAnchorElement>();
	for (const a of root.querySelectorAll<HTMLAnchorElement>('[data-pt-link]'))
		if (!links.has(a.getAttribute('href')!)) links.set(a.getAttribute('href')!, a);

	// A per-browser convenience: the last few dashboards opened from here,
	// so the usual stop is one click from the top.
	const paintRecent = () => {
		const box = root.querySelector<HTMLElement>('[data-pt-recent]');
		const list = root.querySelector<HTMLElement>('[data-pt-recent-list]');
		if (!box || !list) return;
		const items = readRecent()
			.map((h) => links.get(h))
			.filter((a): a is HTMLAnchorElement => !!a);
		list.replaceChildren(
			...items.map((a) => {
				const li = document.createElement('li');
				const c = a.cloneNode(true) as HTMLAnchorElement;
				c.className = 'pt-chip';
				c.querySelector('.pt-link__copy')?.remove();
				c.querySelector('.pt-link__out')?.remove();
				li.append(c);
				return li;
			}),
		);
		box.hidden = !items.length;
		const none = root.querySelector<HTMLElement>('[data-pt-recent-none]');
		if (none) none.hidden = items.length > 0;
	};

	const filter = () => {
		const q = input?.value.trim() ?? '';
		let shown = 0;
		for (const g of groups) {
			let n = 0;
			for (const li of g.querySelectorAll<HTMLElement>('[data-pt-item]')) {
				const on = !q || matches(li.dataset['ptText'] ?? '', q);
				li.hidden = !on;
				if (on) n++;
			}
			g.hidden = !n;
			const count = g.querySelector('[data-pt-count]');
			if (count) count.textContent = String(n);
			shown += n;
		}
		if (none) none.hidden = shown > 0;
		const recent = root.querySelector<HTMLElement>('[data-pt-recent]');
		if (recent && q) recent.hidden = true;
		else paintRecent();
		if (status)
			status.textContent = q
				? `${shown} match${shown === 1 ? '' : 'es'}${shown ? ', Enter opens the first' : ''}`
				: '';
	};

	const first = () =>
		groups
			.flatMap((g) => Array.from(g.querySelectorAll<HTMLElement>('[data-pt-item]')))
			.find((li) => !li.hidden)
			?.querySelector<HTMLAnchorElement>('[data-pt-link]');

	const onInputKey = (e: KeyboardEvent) => {
		if (e.key === 'Enter') {
			const a = first();
			if (!a) return;
			e.preventDefault();
			a.click();
		} else if (e.key === 'Escape' && input?.value) {
			e.preventDefault();
			input.value = '';
			filter();
		}
	};

	const onClick = (e: MouseEvent) => {
		const a = (e.target as Element).closest<HTMLAnchorElement>('a[href]');
		if (!a || !root.contains(a)) return;
		try {
			localStorage.setItem(
				RECENT_KEY,
				JSON.stringify(pushRecent(readRecent(), a.getAttribute('href')!)),
			);
		} catch {
			/* storage off */
		}
	};

	input?.addEventListener('input', filter);
	input?.addEventListener('keydown', onInputKey);
	root.addEventListener('click', onClick);
	filter();

	return () => {
		input?.removeEventListener('input', filter);
		input?.removeEventListener('keydown', onInputKey);
		root.removeEventListener('click', onClick);
	};
}
