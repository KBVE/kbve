import { describe, expect, it } from 'vitest';
import { fileTitle } from './reel';

describe('reel tracks', () => {
	it('names a file by its song', () => {
		expect(fileTitle('Album/01 - Song Name.flac')).toBe('Song Name');
		expect(fileTitle('02_another_one.mp3')).toBe('another one');
		expect(fileTitle('Live at Somewhere.m4a')).toBe('Live at Somewhere');
		expect(fileTitle('1999.mp3')).toBe('1999');
	});
});
