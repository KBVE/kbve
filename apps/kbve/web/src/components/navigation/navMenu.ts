const HOVER = '(hover: hover) and (min-width: 34rem)';
const LEAVE_MS = 200;

function bindMenu(menu: HTMLElement): () => void {
	const find = (sel: string) => menu.querySelector<HTMLElement>(sel);
	const trigger = find('.dnav__trigger');
	const panel = find('.dnav__panel');
	const scrim = find('.dnav__scrim');
	if (!trigger || !panel || !scrim) return () => {};

	const ac = new AbortController();
	const { signal } = ac;
	const hover = window.matchMedia(HOVER);
	const groups = panel.querySelectorAll<HTMLElement>('[data-nav-key]');
	let open = false;
	let leaving = 0;

	const paint = () => {
		trigger.setAttribute('aria-expanded', String(open));
		find('.dnav__chevron')?.classList.toggle('dnav__chevron--open', open);
		panel.hidden = !open;
		scrim.hidden = !open || hover.matches;
	};

	const openPath = (path: string) => {
		for (const button of groups) {
			const key = button.dataset.navKey ?? '';
			const on = path === key || path.startsWith(`${key}/`);
			button.setAttribute('aria-expanded', String(on));
			button
				.querySelector('.dnav__row-chevron')
				?.classList.toggle('dnav__row-chevron--open', on);
			const list = button.nextElementSibling as HTMLElement | null;
			if (list) list.hidden = !on;
		}
	};

	const stay = () => window.clearTimeout(leaving);

	const setOpen = (on: boolean) => {
		open = on;
		paint();
	};

	const close = () => {
		stay();
		setOpen(false);
		openPath('');
	};

	const dismiss = () => {
		const held = panel.contains(document.activeElement);
		close();
		if (held) trigger.focus();
	};

	menu.addEventListener(
		'click',
		(e) => {
			const el = e.target as Element;
			if (el.closest('.dnav__trigger')) {
				setOpen(!open);
				openPath('');
				return;
			}
			if (el.closest('.dnav__panel-close')) return dismiss();
			if (el.closest('.dnav__scrim, a.dnav__row')) return close();
			const group = el.closest<HTMLElement>('[data-nav-key]');
			if (!group) return;
			const { navKey = '', navParent = '' } = group.dataset;
			openPath(
				group.getAttribute('aria-expanded') === 'true' ? navParent : navKey,
			);
		},
		{ signal },
	);

	const onEnter = (el: HTMLElement, run: () => void) =>
		el.addEventListener('mouseenter', () => hover.matches && run(), { signal });

	onEnter(menu, stay);
	onEnter(trigger, () => {
		stay();
		setOpen(true);
	});
	panel
		.querySelectorAll<HTMLElement>('[data-nav-enter]')
		.forEach((row) => onEnter(row, () => openPath(row.dataset.navEnter ?? '')));
	menu.addEventListener(
		'mouseleave',
		() => {
			if (!hover.matches || !open) return;
			stay();
			leaving = window.setTimeout(close, LEAVE_MS);
		},
		{ signal },
	);

	hover.addEventListener('change', paint, { signal });
	window.addEventListener(
		'keydown',
		(e) => {
			if (open && e.key === 'Escape') dismiss();
		},
		{ signal },
	);
	document.addEventListener(
		'pointerdown',
		(e) => {
			if (open && !menu.contains(e.target as Node)) close();
		},
		{ signal },
	);

	trigger.setAttribute('data-ready', '');
	if (trigger.hasAttribute('data-pending')) {
		trigger.removeAttribute('data-pending');
		setOpen(true);
	}

	return () => {
		ac.abort();
		close();
		trigger.removeAttribute('data-ready');
	};
}

/** Opens and closes every menu under `root`, whose markup is NavMenu.astro's. */
export function bindNavMenus(root: HTMLElement): () => void {
	const unbinds = Array.from(
		root.querySelectorAll<HTMLElement>('[data-nav-menu]'),
		bindMenu,
	);
	return () => unbinds.forEach((unbind) => unbind());
}

interface Flag {
	subscribe(fn: (on: boolean) => void): () => void;
}

/** Staff rows ship hidden; this shows them while `staff` is true. */
export function bindNavStaff(root: ParentNode, staff: Flag): () => void {
	return staff.subscribe((on) => {
		root.querySelectorAll<HTMLElement>('[data-nav-staff]').forEach((row) => {
			row.hidden = !on;
		});
	});
}
