// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import type { Deck, DeckState } from './deck';
import type { Source, Track } from './queue';
import { SwitchDeck } from './switch';

function fake(source: Source, log: string[]) {
	let listen: (s: DeckState) => void = () => {};
	const d: Deck & { emit: (s: DeckState) => void } = {
		source,
		load: (t: Track) => log.push(`${source} load ${t.id}`),
		play: () => log.push(`${source} play`),
		pause: () => log.push(`${source} pause`),
		prime: () => log.push(`${source} prime`),
		seek: () => {},
		setVolume: (v) => log.push(`${source} vol ${v}`),
		time: () => (source === 'reel' ? 7 : 3),
		duration: () => 0,
		onState: (l) => (listen = l),
		emit: (s) => listen(s),
		destroy: () => {},
	};
	return d;
}

describe('switch deck', () => {
	it('plays each track on its own source, and hears only that one', () => {
		const log: string[] = [];
		const made: Record<string, ReturnType<typeof fake>> = {};
		const host = document.createElement('div');
		const d = new SwitchDeck(
			host,
			{
				youtube: () => (made.youtube = fake('youtube', log)),
				reel: () => (made.reel = fake('reel', log)),
			},
			['youtube', 'reel'],
		);
		const heard: DeckState[] = [];
		d.onState((s) => heard.push(s));
		d.prime();
		expect(log).toEqual(['youtube prime', 'reel prime']);
		d.load({ source: 'youtube', id: 'y', title: '' }, true);
		d.load({ source: 'reel', id: 't/1', title: '' }, true);
		expect(log.slice(2)).toEqual([
			'youtube load y',
			'youtube pause',
			'reel load t/1',
		]);
		expect(host.dataset.source).toBe('reel');
		expect(d.time()).toBe(7);
		made.youtube.emit('ended');
		made.reel.emit('playing');
		expect(heard).toEqual(['playing']);
		expect(host.querySelectorAll('.jb-src').length).toBe(2);
	});

	it('makes a source only when first asked for', () => {
		const host = document.createElement('div');
		const log: string[] = [];
		const d = new SwitchDeck(host, {
			youtube: () => fake('youtube', log),
			reel: () => fake('reel', log),
		});
		expect(host.children.length).toBe(0);
		d.load({ source: 'reel', id: 't/0', title: '' }, false);
		expect(host.querySelectorAll('[data-source=reel]').length).toBe(1);
	});
});
