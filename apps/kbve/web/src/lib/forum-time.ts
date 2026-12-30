const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
	['day', 864e5],
	['hour', 36e5],
	['minute', 6e4],
];
const WEEK = 7 * 864e5;

// The server renders a plain date so the page reads without script; within a
// week that becomes "3 hours ago", and the full time is always on hover.
export function relativizeTimes(root: ParentNode = document) {
	const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: 'auto' });
	const full = new Intl.DateTimeFormat(undefined, {
		dateStyle: 'medium',
		timeStyle: 'short',
	});
	const now = Date.now();
	for (const el of root.querySelectorAll<HTMLTimeElement>('time[datetime]')) {
		const at = Date.parse(el.dateTime);
		if (Number.isNaN(at)) continue;
		el.title = full.format(at);
		const ago = now - at;
		if (ago >= WEEK) continue;
		const unit = UNITS.find(([, ms]) => ago >= ms);
		el.textContent = unit
			? rtf.format(-Math.floor(ago / unit[1]), unit[0])
			: 'just now';
	}
}
