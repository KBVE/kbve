import { afterEach, describe, expect, it, vi } from 'vitest';
import { bindReplay, replay, revealOnView } from './index';

const reduce = (on: boolean) => vi.stubGlobal('matchMedia', (q: string) => ({ matches: on && q.includes('reduce') }) as MediaQueryList);

afterEach(() => {
	vi.unstubAllGlobals();
	document.body.innerHTML = '';
	document.getElementById('kb-tip')?.remove();
});

describe('revealOnView', () => {
	it('reveals each match once it is in view, and only then', () => {
		let fire: (e: Partial<IntersectionObserverEntry>[]) => void = () => {};
		const unobserve = vi.fn();
		vi.stubGlobal(
			'IntersectionObserver',
			class {
				constructor(cb: (e: Partial<IntersectionObserverEntry>[]) => void) {
					fire = cb;
				}
				observe() {}
				unobserve = unobserve;
				disconnect() {}
			},
		);
		document.body.innerHTML = '<div data-reveal id="a"></div><div data-reveal id="b"></div>';
		revealOnView();
		const [a, b] = ['a', 'b'].map((id) => document.getElementById(id)!);
		fire([{ target: a, isIntersecting: true }, { target: b, isIntersecting: false }]);
		expect(a.hasAttribute('data-revealed')).toBe(true);
		expect(b.hasAttribute('data-revealed')).toBe(false);
		expect(unobserve).toHaveBeenCalledWith(a);
		expect(document.documentElement.hasAttribute('data-motion-js')).toBe(true);
	});

	it('shows everything at once where nothing can watch the screen', () => {
		vi.stubGlobal('IntersectionObserver', undefined);
		document.body.innerHTML = '<div data-reveal></div>';
		revealOnView();
		expect(document.querySelector('[data-revealed]')).not.toBeNull();
	});
});

describe('replay', () => {
	it('starts the element over and waits for what is running', async () => {
		document.body.innerHTML = '<div data-revealed></div>';
		const el = document.body.firstElementChild as HTMLElement;
		let done!: () => void;
		const finished = new Promise<void>((r) => (done = r));
		el.getAnimations = () => [{ finished, effect: { getTiming: () => ({ iterations: 1 }) } } as unknown as Animation];
		let over = false;
		const p = replay(el).then(() => (over = true));
		await Promise.resolve();
		expect(el.hasAttribute('data-revealed')).toBe(true);
		expect(over).toBe(false);
		done();
		await p;
		expect(over).toBe(true);
	});

	it('starts over what inside it revealed on its own', async () => {
		document.body.innerHTML = '<div id="card"><section data-revealed></section></div>';
		const inner = document.querySelector('section')!;
		const off = vi.spyOn(inner, 'removeAttribute');
		await replay(document.getElementById('card')!);
		expect(off).toHaveBeenCalledWith('data-revealed');
		expect(inner.hasAttribute('data-revealed')).toBe(true);
	});
});

describe('bindReplay', () => {
	it('says it is playing until the motion ends', async () => {
		reduce(false);
		document.body.innerHTML = '<button>Replay</button><div data-revealed></div>';
		const [button, target] = [document.querySelector('button')!, document.querySelector('div')!];
		let done!: () => void;
		target.getAnimations = () => [{ finished: new Promise<void>((r) => (done = r)), effect: { getTiming: () => ({ iterations: 1 }) } } as unknown as Animation];
		bindReplay(button, target);
		button.click();
		await Promise.resolve();
		expect(button.textContent).toBe('Playing…');
		expect(button.getAttribute('aria-busy')).toBe('true');
		done();
		await new Promise((r) => setTimeout(r));
		expect(button.textContent).toBe('Replay');
		expect(button.hasAttribute('aria-busy')).toBe(false);
	});

	it('does not restart what it is already playing', () => {
		reduce(false);
		document.body.innerHTML = '<button aria-busy="true">Playing…</button><div data-revealed></div>';
		const [button, target] = [document.querySelector('button')!, document.querySelector('div')!];
		target.getAnimations = vi.fn(() => []);
		bindReplay(button, target);
		button.click();
		expect(target.getAnimations).not.toHaveBeenCalled();
	});

	it('tells a reader who asked for less motion why nothing moves', () => {
		reduce(true);
		document.body.innerHTML = '<button>Replay</button><div data-revealed></div>';
		const [button, target] = [document.querySelector('button')!, document.querySelector('div')!];
		bindReplay(button, target);
		button.focus();
		button.matches = () => true;
		button.dispatchEvent(new Event('focus'));
		expect(document.getElementById('kb-tip')?.textContent).toContain('Motion is off');
		button.click();
		expect(button.textContent).toBe('Replay');
	});
});
