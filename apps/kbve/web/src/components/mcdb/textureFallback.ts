const SELECTOR = 'img[data-mc-texture]';

export function missingGlyph(ref: string): string {
	return ref.charAt(0).toUpperCase();
}

// Primary and fallback are two guesses at the same texture (item vs block
// atlas); only when both fail does the glyph replace the image.
export function nextTextureStep(
	currentSrc: string,
	fallback: string,
): 'fallback' | 'glyph' {
	return fallback && !currentSrc.endsWith(fallback) ? 'fallback' : 'glyph';
}

export function handleTextureError(img: HTMLImageElement): void {
	if (!img.matches(SELECTOR)) return;
	const ref = img.dataset.mcRef ?? '';
	const fallback = img.dataset.mcFallback ?? '';

	if (nextTextureStep(img.getAttribute('src') ?? '', fallback) === 'fallback') {
		img.src = fallback;
		return;
	}

	const size = Number(img.getAttribute('width')) || 32;
	const glyph = document.createElement('span');
	glyph.className = `${img.className} kbve-mc-tex--missing`;
	glyph.style.width = `${size}px`;
	glyph.style.height = `${size}px`;
	glyph.style.fontSize = `${size * 0.5}px`;
	glyph.setAttribute('aria-label', img.alt || ref);
	glyph.textContent = missingGlyph(ref);
	img.replaceWith(glyph);
}

export function sweepFailedTextures(root: ParentNode): void {
	for (const img of root.querySelectorAll<HTMLImageElement>(SELECTOR)) {
		if (img.complete && img.naturalWidth === 0 && img.getAttribute('src')) {
			handleTextureError(img);
		}
	}
}
