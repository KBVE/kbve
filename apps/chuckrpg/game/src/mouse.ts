/** How far the mouse went, in its own dots. Safari puts all moves of a frame into one event but gives only the last one's way (WebKit bug 235116); the others are still in its parts. */
export function moved(e: PointerEvent): [x: number, y: number] {
	const parts = e.getCoalescedEvents?.() ?? [];
	const last = parts.at(-1);
	// A browser that adds them up itself has more in the whole than in the last.
	if (parts.length < 2 || last!.movementX !== e.movementX || last!.movementY !== e.movementY) return [e.movementX, e.movementY];
	return [parts.reduce((n, p) => n + p.movementX, 0), parts.reduce((n, p) => n + p.movementY, 0)];
}
