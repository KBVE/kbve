const LAYOUT_KEY = 'kbve-chat:layout';
const SIDES = ['rail', 'users'] as const;

export function mountLayout(root: HTMLElement): void {
	const desktop = matchMedia('(min-width: 901px)');

	const save = () => {
		try {
			localStorage.setItem(
				LAYOUT_KEY,
				JSON.stringify({ rail: root.dataset.rail, users: root.dataset.users }),
			);
		} catch {}
	};

	const panel = (side: string) =>
		root.querySelector<HTMLElement>(`[data-panel="${side}"]`);

	const sync = () => {
		for (const btn of root.querySelectorAll<HTMLElement>('[data-target]')) {
			const side = btn.dataset.target!;
			const open = desktop.matches
				? root.dataset[side] !== 'closed'
				: !!panel(side)?.classList.contains(`kbve-chat__${side}--open`);
			btn.setAttribute('aria-expanded', String(open));
		}
	};

	const closeDrawers = () => {
		for (const side of SIDES)
			panel(side)?.classList.remove(`kbve-chat__${side}--open`);
		sync();
	};

	sync();
	desktop.addEventListener('change', closeDrawers);

	root.addEventListener('click', (e) => {
		const target = e.target as HTMLElement;
		const btn = target.closest<HTMLElement>('[data-target]');
		if (btn?.dataset.target) {
			const side = btn.dataset.target;
			if (desktop.matches) {
				root.dataset[side] =
					root.dataset[side] === 'closed' ? 'open' : 'closed';
				save();
			} else {
				const opening = !panel(side)?.classList.contains(
					`kbve-chat__${side}--open`,
				);
				closeDrawers();
				if (opening) panel(side)?.classList.add(`kbve-chat__${side}--open`);
			}
			sync();
			return;
		}
		if (desktop.matches) return;
		// A drawer covers the room on a phone: a tap outside it, or a channel
		// picked inside it, means the reader is done with it.
		if (
			!target.closest('[data-panel]') ||
			target.closest('.kbve-chat__channel-item')
		) {
			closeDrawers();
		}
	});

	document.addEventListener('keydown', (e) => {
		if (e.key === 'Escape' && !desktop.matches) closeDrawers();
	});
}
