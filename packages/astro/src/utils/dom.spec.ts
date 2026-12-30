import { describe, expect, it } from 'vitest';
import { h, keyed } from './dom';

const ids = (parent: Element) =>
	Array.from(parent.children).map((c) => (c as HTMLElement).dataset.key);

describe('keyed', () => {
	it('reuses surviving rows and moves only what changed', () => {
		const list = h('div');
		const make = (k: string) => h('span', null, k);
		keyed(list, ['a', 'b', 'c'], (k) => k, make);
		const [a, b, c] = Array.from(list.children);

		keyed(list, ['c', 'a', 'd'], (k) => k, make);

		expect(ids(list)).toEqual(['c', 'a', 'd']);
		expect(list.children[0]).toBe(c);
		expect(list.children[1]).toBe(a);
		expect(b.isConnected).toBe(false);
	});

	it('paints new and surviving rows alike', () => {
		const list = h('div');
		const paint = (node: HTMLElement, item: { k: string; n: number }) => {
			node.textContent = `${item.k}${item.n}`;
		};
		keyed(
			list,
			[{ k: 'a', n: 1 }],
			(i) => i.k,
			() => h('span'),
			paint,
		);
		keyed(
			list,
			[
				{ k: 'a', n: 2 },
				{ k: 'b', n: 1 },
			],
			(i) => i.k,
			() => h('span'),
			paint,
		);
		expect(list.textContent).toBe('a2b1');
	});

	it('drops unkeyed children such as a server-rendered placeholder', () => {
		const list = h('div', null, h('p', null, 'placeholder'));
		keyed(
			list,
			['x'],
			(k) => k,
			() => h('span'),
		);
		expect(ids(list)).toEqual(['x']);
	});
});
