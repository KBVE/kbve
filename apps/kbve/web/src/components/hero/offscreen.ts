/** Marks each element `data-offscreen` while it is out of view, so the
 *  `[data-offscreen]` rule in bento.css can pause its looping animations:
 *  one running anywhere makes the browser recomposite the whole page every
 *  frame, which kept the main thread busy with nothing on screen moving. */
export function markOffscreen(
	els: Iterable<Element>,
	onChange?: (el: Element, offscreen: boolean) => void,
	margin = '200px 0px',
): () => void {
	const io = new IntersectionObserver(
		(entries) => {
			for (const e of entries) {
				e.target.toggleAttribute('data-offscreen', !e.isIntersecting);
				onChange?.(e.target, !e.isIntersecting);
			}
		},
		{ rootMargin: margin },
	);
	for (const el of els) io.observe(el);
	return () => io.disconnect();
}
