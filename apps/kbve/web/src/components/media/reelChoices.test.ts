import { describe, expect, it } from 'vitest';
import {
	addShift,
	episodeLabels,
	lowerLevel,
	pickLevel,
	pickSubtitle,
	pickTrack,
	shiftLabel,
	subtitleChoice,
} from './reelChoices';

const levels = [
	{ index: 2, label: 'Original' },
	{ index: 1, label: '720p' },
	{ index: 0, label: '480p' },
];

describe('quality', () => {
	it('starts at the best and keeps a named choice', () => {
		expect(pickLevel(levels, null)).toBe(2);
		expect(pickLevel(levels, '480p')).toBe(0);
		expect(pickLevel(levels, '8K')).toBe(2);
		expect(pickLevel([], null)).toBeNull();
	});

	it('steps down until there is nothing lower', () => {
		expect(lowerLevel(levels, 2)).toBe(1);
		expect(lowerLevel(levels, 0)).toBeNull();
		expect(lowerLevel(levels, null)).toBeNull();
	});
});

describe('tracks', () => {
	const tracks = [
		{ index: 0, label: '1 · eng', lang: 'eng' },
		{ index: 1, label: '2 · Commentary' },
	];
	it('follow the remembered language, and none means none', () => {
		expect(pickTrack(tracks, 'eng')).toBe(0);
		expect(pickTrack(tracks, 'und')).toBe(1);
		expect(pickTrack(tracks, 'fra')).toBeNull();
		expect(pickTrack(tracks, null)).toBeNull();
	});
});

describe('episodes', () => {
	it('drop what they share, at a word', () => {
		expect(
			episodeLabels(['S/Show.S01E01.One.mkv', 'S/Show.S01E02.Two.mkv']),
		).toEqual(['S01E01.One', 'S01E02.Two']);
		expect(episodeLabels(['a/Film.mkv'])).toEqual(['Film']);
		expect(episodeLabels(['E1.mkv', 'E1.avi'])).toEqual(['E1', 'E1']);
	});
});

describe('subtitles', () => {
	const all = [
		{ index: 0, label: '1', lang: 'fr' },
		{ index: 1, label: '2', lang: 'en', forced: true },
		{ index: 2, label: '3', lang: 'en' },
	];
	const mine = ['en-US', 'en'];
	it('come on by themselves for a foreign film', () => {
		expect(pickSubtitle(all, null, 'ja', mine)).toBe(2);
		expect(pickSubtitle(all, null, 'ja', ['de'])).toBeNull();
	});
	it('are only the forced ones in your own language, or when unknown', () => {
		expect(pickSubtitle(all, null, 'en', mine)).toBe(1);
		expect(pickSubtitle(all, null, undefined, mine)).toBe(1);
		expect(pickSubtitle(all.slice(2), null, 'en', mine)).toBeNull();
	});
	it('follow a choice made by hand, off included', () => {
		expect(pickSubtitle(all, 'fr', 'en', mine)).toBe(0);
		expect(pickSubtitle(all, 'en', 'en', mine)).toBe(2);
		expect(pickSubtitle(all, subtitleChoice(undefined), 'ja', mine)).toBeNull();
		expect(subtitleChoice({ index: 0, label: '1' })).toBe('und');
	});
});

describe('subtitle timing', () => {
	it('lands on round numbers and stops at the limit', () => {
		expect(addShift(addShift(0.1, 0.1), 0.1)).toBe(0.3);
		expect(addShift(0.1, -0.1)).toBe(0);
		expect(addShift(29.9, 1)).toBe(30);
		expect(addShift(-30, -1)).toBe(-30);
	});
	it('says which way', () => {
		expect(shiftLabel(0)).toBe('in sync');
		expect(shiftLabel(2.5)).toBe('2.5 s later');
		expect(shiftLabel(-0.3)).toBe('0.3 s earlier');
	});
});
