import { describe, expect, it } from 'vitest';
import { missingGlyph, nextTextureStep } from './textureFallback';
import { mcTextureUrls } from './texture';

describe('nextTextureStep', () => {
	it('tries the fallback once, then gives up to the glyph', () => {
		const { primary, fallback } = mcTextureUrls('stone', 'block');
		expect(nextTextureStep(primary, fallback)).toBe('fallback');
		expect(nextTextureStep(fallback, fallback)).toBe('glyph');
	});

	it('goes straight to the glyph when there is no fallback', () => {
		expect(nextTextureStep('/mc/textures/item/x.png', '')).toBe('glyph');
	});
});

describe('missingGlyph', () => {
	it('is the upper-cased first letter of the ref', () => {
		expect(missingGlyph('diamond_sword')).toBe('D');
		expect(missingGlyph('')).toBe('');
	});
});
