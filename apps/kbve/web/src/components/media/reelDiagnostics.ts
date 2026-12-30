import { DroidEvents, type ReelStreamPayload } from '@kbve/droid';
import { finder, setRows, setText } from '../dashboard/binder';
import { esc } from '../dashboard/html';
import { $reelStatus } from './reelService';

const CODE_HINT: Record<string, string> = {
	'sign-in': 'Sign in as staff to watch.',
	'not-found': 'This reel no longer exists on the server.',
	reaped: 'Expired from the cache — re-add it to watch.',
	'download-failed': 'The download failed on the server.',
	'token-expired': 'Media token expired — refreshing automatically.',
	network: 'Network hiccup reaching the stream.',
	media: 'Decoder error — rebuilding the buffer.',
	'manifest-flip': 'Stream changed shape.',
	'transcode-timeout': 'Still preparing the first pieces.',
	unsupported: 'This browser or delivery mode is unsupported.',
	unknown: 'Unexpected error.',
};

const STAGE_TONE: Record<string, string> = {
	loading: 'info',
	probing: 'info',
	playing: 'ok',
	reconnecting: 'warn',
	error: 'crit',
};

const MAX_LOG = 25;

const time = (ts: number) =>
	new Date(ts).toLocaleTimeString([], {
		hour: '2-digit',
		minute: '2-digit',
		second: '2-digit',
	});

/** One log line per playback event, newest first. */
export function logRows(log: ReelStreamPayload[]): string {
	return [...log]
		.reverse()
		.map((e) => {
			const hint = e.code ? `: ${CODE_HINT[e.code] ?? e.code}` : '';
			const tries =
				e.stage === 'reconnecting' && e.attempt && e.max
					? ` (${e.attempt}/${e.max})`
					: '';
			return `<li class="reel-diag__ev" data-tone="${STAGE_TONE[e.stage] ?? ''}"><span class="reel-diag__time">${time(e.timestamp)}</span><span class="reel-diag__msg"><span class="reel-diag__stage">${esc(e.stage)}</span>${esc(e.message)}${esc(hint)}${tries}</span></li>`;
		})
		.join('');
}

/** Stream activity: what the player reported on the droid bus. */
export function bindDiagnostics(root: HTMLElement): () => void {
	const $ = finder(root);
	const log: ReelStreamPayload[] = [];
	const paint = () => {
		const s = $reelStatus.get();
		setText(
			$('[data-diag-meta]'),
			s?.stage === 'reconnecting' && s.attempt && s.max
				? `reconnecting ${s.attempt}/${s.max}`
				: '',
		);
		const note = $<HTMLElement>('[data-diag-note]');
		if (note) note.hidden = log.length > 0;
		const list = $('[data-diag-log]');
		if (list) setRows(list, logRows(log));
	};
	const heard = (p: ReelStreamPayload) => {
		log.push(p);
		if (log.length > MAX_LOG) log.shift();
		paint();
	};
	DroidEvents.on('reel-stream', heard);
	const unlisten = $reelStatus.listen(paint);
	paint();
	return () => {
		DroidEvents.off('reel-stream', heard);
		unlisten();
	};
}
