// Motion that plays once when it comes into view, can be played again, and stands
// still for anyone who asks for less. Effects are named in `data-motion`; see motion.css.
import { hideTip, showTip } from '../tooltip/tip';
import './motion.css';

export const reducedMotion = () => typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

/** Marks each `selector` match `data-revealed` the first time enough of it is in view. */
export function revealOnView(root: ParentNode = document, selector = '[data-reveal]', threshold = 0.4): () => void {
	document.documentElement.setAttribute('data-motion-js', '');
	const all = [...root.querySelectorAll<HTMLElement>(selector)];
	if (typeof IntersectionObserver !== 'function') {
		for (const el of all) el.setAttribute('data-revealed', '');
		return () => {};
	}
	const seen = new IntersectionObserver(
		(entries) => {
			for (const e of entries) {
				if (!e.isIntersecting) continue;
				e.target.setAttribute('data-revealed', '');
				seen.unobserve(e.target);
			}
		},
		{ threshold },
	);
	for (const el of all) seen.observe(el);
	return () => seen.disconnect();
}

/** Plays `el`, and whatever inside it reveals on its own, again from the start; resolves once its finite animations have ended. */
export async function replay(el: HTMLElement): Promise<void> {
	const roots = [el, ...el.querySelectorAll<HTMLElement>('[data-revealed]')];
	for (const r of roots) r.removeAttribute('data-revealed');
	void el.offsetWidth;
	for (const r of roots) r.setAttribute('data-revealed', '');
	const running = (el.getAnimations?.({ subtree: true }) ?? []).filter((a) => a.effect?.getTiming().iterations !== Infinity);
	await Promise.allSettled(running.map((a) => a.finished));
}

export interface ReplayText {
	idle: string;
	busy: string;
	tip: string;
	still: string;
}

const TEXT: ReplayText = {
	idle: 'Replay',
	busy: 'Playing…',
	tip: 'Plays it again from the start',
	still: 'Motion is off: this device asks for less of it',
};

/** Wires `button` to replay `target`, saying so on the button and in the shared tooltip. */
export function bindReplay(button: HTMLButtonElement, target: HTMLElement, text: Partial<ReplayText> = {}): () => void {
	const t = { ...TEXT, ...text };
	const say = (label: string) => {
		if (button.matches(':hover, :focus-visible')) showTip(button, { label }, 'top');
	};
	const enter = () => say(reducedMotion() ? t.still : t.tip);
	const leave = () => hideTip();
	const click = async () => {
		if (reducedMotion()) return say(t.still);
		if (button.getAttribute('aria-busy') === 'true') return;
		button.setAttribute('aria-busy', 'true');
		button.textContent = t.busy;
		say(t.busy);
		await replay(target);
		button.removeAttribute('aria-busy');
		button.textContent = t.idle;
		say(t.tip);
	};
	button.addEventListener('pointerenter', enter);
	button.addEventListener('focus', enter);
	button.addEventListener('pointerleave', leave);
	button.addEventListener('blur', leave);
	button.addEventListener('click', click);
	return () => {
		button.removeEventListener('pointerenter', enter);
		button.removeEventListener('focus', enter);
		button.removeEventListener('pointerleave', leave);
		button.removeEventListener('blur', leave);
		button.removeEventListener('click', click);
	};
}
