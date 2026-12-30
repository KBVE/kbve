export type Countdown = {
	expired: boolean;
	days: number;
	hours: number;
	minutes: number;
	seconds: number;
	totalMs: number;
};

export function countdown(iso: string | null | undefined, now = Date.now()): Countdown {
	const ms = iso ? new Date(iso).getTime() - now : NaN;
	if (!(ms > 0))
		return {
			expired: true,
			days: 0,
			hours: 0,
			minutes: 0,
			seconds: 0,
			totalMs: 0,
		};
	const totalSec = Math.floor(ms / 1000);
	return {
		expired: false,
		days: Math.floor(totalSec / 86400),
		hours: Math.floor((totalSec % 86400) / 3600),
		minutes: Math.floor((totalSec % 3600) / 60),
		seconds: totalSec % 60,
		totalMs: ms,
	};
}

export function formatCountdown(c: Countdown): string {
	if (c.expired) return 'expired';
	if (c.days > 0) return `${c.days}d ${c.hours}h`;
	if (c.hours > 0) return `${c.hours}h ${c.minutes}m`;
	if (c.minutes > 0)
		return `${c.minutes}m ${c.seconds.toString().padStart(2, '0')}s`;
	return `${c.seconds}s`;
}
