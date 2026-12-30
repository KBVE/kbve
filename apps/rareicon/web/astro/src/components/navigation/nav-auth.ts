import { $auth } from '@kbve/droid';
import type { AuthState } from '@kbve/droid';

/**
 * The nav's account widget: a link, a button and a dropdown.
 *
 * It was a React island, which cost React, react-dom and the runtime -- about
 * 180KB -- to render three states off a store that is already a nanostore.
 * Subscribing to that store directly is what the island was doing anyway, one
 * framework removed. The markup and class names are the ones the header's
 * stylesheet already describes, so nothing about how it looks lives here.
 */

const PROFILE_ICON =
	'<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>';
const SIGNOUT_ICON =
	'<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><polyline points="16 17 21 12 16 7"/><line x1="21" y1="12" x2="9" y2="12"/>';
const CHEVRON_ICON = '<path d="m6 9 6 6 6-6"/>';

function icon(paths: string, size: number, className?: string): SVGElement {
	const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
	svg.setAttribute('viewBox', '0 0 24 24');
	svg.setAttribute('width', String(size));
	svg.setAttribute('height', String(size));
	svg.setAttribute('fill', 'none');
	svg.setAttribute('stroke', 'currentColor');
	svg.setAttribute('stroke-width', '2');
	svg.setAttribute('stroke-linecap', 'round');
	svg.setAttribute('stroke-linejoin', 'round');
	svg.setAttribute('aria-hidden', 'true');
	if (className) svg.setAttribute('class', className);
	svg.innerHTML = paths;
	return svg;
}

function el<K extends keyof HTMLElementTagNameMap>(
	tag: K,
	className?: string,
	text?: string,
): HTMLElementTagNameMap[K] {
	const node = document.createElement(tag);
	if (className) node.className = className;
	if (text !== undefined) node.textContent = text;
	return node;
}

function avatar(auth: AuthState, className: string): HTMLElement {
	if (auth.avatar) {
		const img = el('img', className);
		img.src = auth.avatar;
		img.alt = auth.name ?? '';
		return img;
	}
	const initial = (auth.name || 'A').charAt(0).toUpperCase();
	return el('div', `${className} ri-nav-avatar--fallback`, initial);
}

function menuItem(
	href: string,
	label: string,
	paths: string,
	danger = false,
): HTMLLIElement {
	const li = el('li');
	const a = el(
		'a',
		danger
			? 'ri-nav-dropdown__item ri-nav-dropdown__item--danger'
			: 'ri-nav-dropdown__item',
	);
	a.href = href;
	a.setAttribute('role', 'menuitem');
	a.append(icon(paths, 16), document.createTextNode(label));
	li.append(a);
	return li;
}

function buildDropdown(auth: AuthState, onNavigate: () => void): HTMLElement {
	const menu = el('div', 'ri-nav-dropdown');
	menu.setAttribute('role', 'menu');
	menu.style.position = 'fixed';
	menu.style.zIndex = '100';

	const header = el('div', 'ri-nav-dropdown__header');
	header.append(avatar(auth, 'ri-nav-dropdown__avatar'));
	const info = el('div', 'ri-nav-dropdown__info');
	info.append(el('div', 'ri-nav-dropdown__name', auth.name ?? ''));
	header.append(info);

	const profile = el('ul', 'ri-nav-dropdown__menu');
	const profileItem = menuItem('/auth/profile/', 'Profile', PROFILE_ICON);
	profileItem.querySelector('a')?.addEventListener('click', onNavigate);
	profile.append(profileItem);

	const signOut = el('ul', 'ri-nav-dropdown__menu');
	signOut.append(menuItem('/auth/logout/', 'Sign Out', SIGNOUT_ICON, true));

	menu.append(
		header,
		el('div', 'ri-nav-dropdown__divider'),
		profile,
		el('div', 'ri-nav-dropdown__divider'),
		signOut,
	);
	return menu;
}

export function mountNavAuth(slot: HTMLElement): () => void {
	let dropdown: HTMLElement | null = null;
	let button: HTMLButtonElement | null = null;

	const closeMenu = () => {
		dropdown?.remove();
		dropdown = null;
		button?.setAttribute('aria-expanded', 'false');
		const chevron = button?.querySelector('.ri-nav-chevron');
		if (chevron instanceof SVGElement) chevron.style.transform = 'rotate(0)';
		document.removeEventListener('pointerdown', onOutsidePointer);
	};

	const onOutsidePointer = (event: PointerEvent) => {
		// `contains` takes a nullable node, so narrowing costs nothing here and
		// a pointer that began outside the document stays outside the menu.
		const target = event.target instanceof Node ? event.target : null;
		if (dropdown?.contains(target) || button?.contains(target)) return;
		closeMenu();
	};

	const openMenu = (auth: AuthState) => {
		if (!button) return;
		const rect = button.getBoundingClientRect();
		dropdown = buildDropdown(auth, closeMenu);
		dropdown.style.top = `${rect.bottom + 8}px`;
		dropdown.style.right = `${window.innerWidth - rect.right}px`;
		document.body.append(dropdown);
		button.setAttribute('aria-expanded', 'true');
		const chevron = button.querySelector('.ri-nav-chevron');
		if (chevron instanceof SVGElement)
			chevron.style.transform = 'rotate(180deg)';
		document.addEventListener('pointerdown', onOutsidePointer);
	};

	// The store is a map, and the gateway writes to it more than once while it
	// settles -- flags resolving, a profile arriving, a retry. Rebuilding the
	// widget on every one of those would close an open dropdown under the
	// pointer and swap the button out from under a click.
	let rendered: string | null = null;

	const render = (auth: AuthState) => {
		// The sidebar's prepaint guess comes from localStorage alone; this is
		// the gateway's settled answer, and the one sign-in and sign-out move.
		if (auth.tone === 'auth' || auth.tone === 'anon') {
			document.documentElement.dataset.authTone = auth.tone;
		}

		const key = [auth.tone, auth.name, auth.avatar, auth.id].join('\u0000');
		if (key === rendered) return;
		rendered = key;

		closeMenu();
		button = null;
		const inner = el('div', 'ri-nav-auth-inner');

		if (auth.tone === 'loading') {
			const skeleton = el('div', 'ri-skel ri-skel--circle');
			skeleton.style.width = '28px';
			skeleton.style.height = '28px';
			inner.append(skeleton);
		} else if (auth.tone !== 'auth') {
			const link = el('a', 'ri-nav-signin', 'Sign In');
			link.href = '/auth/login/';
			inner.append(link);
		} else {
			button = el('button', 'ri-nav-avatar-btn');
			button.type = 'button';
			button.setAttribute('aria-label', 'User menu');
			button.setAttribute('aria-haspopup', 'true');
			button.setAttribute('aria-expanded', 'false');

			const chevron = icon(CHEVRON_ICON, 12, 'ri-nav-chevron');
			chevron.style.transition = 'transform 0.2s';
			button.append(
				avatar(auth, 'ri-nav-avatar'),
				el('span', 'ri-nav-username', auth.name ?? ''),
				chevron,
			);
			button.addEventListener('click', () =>
				dropdown ? closeMenu() : openMenu(auth),
			);
			inner.append(button);
		}

		slot.replaceChildren(inner);
	};

	const unsubscribe = $auth.subscribe(render);

	// Closing on Escape is the one thing the React version got for free from
	// nothing, and losing it would be a regression a keyboard user notices.
	const onKeydown = (event: KeyboardEvent) => {
		if (event.key === 'Escape') closeMenu();
	};
	document.addEventListener('keydown', onKeydown);

	return () => {
		unsubscribe();
		document.removeEventListener('keydown', onKeydown);
		closeMenu();
	};
}
