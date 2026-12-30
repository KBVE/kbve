import { TOAST_EVENT, type ToastDetail, type ToastTone } from './toast';

const MAX = 3;
const LIFE: Record<ToastTone, number> = {
	success: 4000,
	info: 4000,
	error: 7000,
};
const OUT_MS = 180;

const SVG = 'http://www.w3.org/2000/svg';
const ICONS: Record<ToastTone | 'close', string[]> = {
	success: ['M20 6 9 17l-5-5'],
	error: ['M12 8v4', 'M12 16h.01', 'M12 2a10 10 0 1 0 0 20a10 10 0 1 0 0-20'],
	info: ['M12 16v-4', 'M12 8h.01', 'M12 2a10 10 0 1 0 0 20a10 10 0 1 0 0-20'],
	close: ['M18 6 6 18', 'm6 6 12 12'],
};

function icon(name: keyof typeof ICONS, size: number): SVGSVGElement {
	const svg = document.createElementNS(SVG, 'svg');
	svg.setAttribute('viewBox', '0 0 24 24');
	svg.setAttribute('width', String(size));
	svg.setAttribute('height', String(size));
	svg.setAttribute('fill', 'none');
	svg.setAttribute('stroke', 'currentColor');
	svg.setAttribute('stroke-width', '2.25');
	svg.setAttribute('stroke-linecap', 'round');
	svg.setAttribute('stroke-linejoin', 'round');
	svg.setAttribute('aria-hidden', 'true');
	for (const d of ICONS[name]) {
		const path = document.createElementNS(SVG, 'path');
		path.setAttribute('d', d);
		svg.append(path);
	}
	return svg;
}

interface Live {
	el: HTMLElement;
	key: string;
	close: () => void;
	restart: () => void;
}

export function mountToaster(): void {
	if (window.__dshToaster) return;
	const region = document.createElement('div');
	region.className = 'dsh-toasts';
	region.setAttribute('aria-live', 'polite');
	region.setAttribute('aria-label', 'Notifications');
	document.body.append(region);
	const live: Live[] = [];

	const show = ({ message, tone, duration }: ToastDetail) => {
		if (!message) return;
		const kind: ToastTone = tone in LIFE ? tone : 'info';
		const key = `${kind}:${message}`;
		// A repeated click restarts the toast it already raised.
		const same = live.find((t) => t.key === key);
		if (same) return same.restart();

		const life = duration && duration > 0 ? duration : LIFE[kind];
		const el = document.createElement('div');
		el.className = `dsh-toast dsh-toast-${kind}`;
		el.dataset['tone'] = kind;
		if (kind === 'error') el.setAttribute('role', 'alert');
		el.style.setProperty('--dsh-toast-life', `${life}ms`);

		const mark = document.createElement('span');
		mark.className = 'dsh-toast-icon';
		mark.append(icon(kind, 15));
		const text = document.createElement('p');
		text.className = 'dsh-toast-text';
		text.textContent = message;
		const x = document.createElement('button');
		x.type = 'button';
		x.className = 'dsh-toast-close';
		x.setAttribute('aria-label', 'Dismiss');
		x.append(icon('close', 14));
		const bar = document.createElement('span');
		bar.className = 'dsh-toast-bar';
		bar.setAttribute('aria-hidden', 'true');
		el.append(mark, text, x, bar);

		let left = life;
		let since = 0;
		let timer = 0;
		let gone = false;
		const run = () => {
			if (timer || gone) return;
			since = Date.now();
			timer = window.setTimeout(close, left);
		};
		const pause = () => {
			if (!timer) return;
			clearTimeout(timer);
			timer = 0;
			left = Math.max(800, left - (Date.now() - since));
		};
		function close() {
			if (gone) return;
			gone = true;
			clearTimeout(timer);
			const at = live.findIndex((t) => t.el === el);
			if (at >= 0) live.splice(at, 1);
			el.classList.add('dsh-toast-out');
			setTimeout(() => el.remove(), OUT_MS);
		}
		const restart = () => {
			clearTimeout(timer);
			timer = 0;
			left = life;
			// Replays the countdown bar from full.
			bar.style.animation = 'none';
			void bar.offsetWidth;
			bar.style.animation = '';
			if (!el.matches(':hover, :focus-within')) run();
		};

		el.addEventListener('mouseenter', pause);
		el.addEventListener('mouseleave', () => {
			if (!el.matches(':focus-within')) run();
		});
		el.addEventListener('focusin', pause);
		el.addEventListener('focusout', (e) => {
			if (
				!el.contains(e.relatedTarget as Node | null) &&
				!el.matches(':hover')
			)
				run();
		});
		x.addEventListener('click', close);

		while (live.length >= MAX) live[0]!.close();
		live.push({ el, key, close, restart });
		region.append(el);
		run();
	};

	window.addEventListener(TOAST_EVENT, (e) =>
		show((e as CustomEvent<ToastDetail>).detail),
	);
	window.__dshToaster = true;
	const queued = window.__dshToastQueue ?? [];
	window.__dshToastQueue = [];
	queued.forEach(show);
}
