import { $auth } from '@kbve/droid';
import { clock, finder, listen, scheduler, setRows, setText } from './binder';
import { STATS, rowsHtml, shapeGames, statValues, summarize, verdict, type FleetReading, type Game } from './gameFleet';
import { loadFleet } from './gameFleetService';
import { homeService } from './homeService';
import { sessionToken } from './sessionFetch';

export type TileStatus = 'live' | 'wip';

export interface Tile {
	key: string;
	label: string;
	description: string;
	href: string;
	icon: 'gamepad' | 'pickaxe' | 'cast';
	status: TileStatus;
	statusNote: string;
}

export const TILES: Tile[] = [
	{
		key: 'rows',
		label: 'ChuckRPG (ROWS)',
		description: 'The ROWS backend, its Agones fleet, who is in the world, and request telemetry.',
		href: '/dashboard/gameops/rows/',
		icon: 'gamepad',
		status: 'live',
		statusNote: 'Fleet and telemetry',
	},
	{
		key: 'mc',
		label: 'Minecraft',
		description: 'The Velocity proxy, lobby and survival: who is online, and a broadcast and teleport console.',
		href: '/dashboard/gameops/mc/',
		icon: 'pickaxe',
		status: 'live',
		statusNote: 'Player list and console',
	},
	{
		key: 'vibeshine',
		label: 'win-2-gmktec',
		description: 'Play the GMKtec Windows machine in the browser.',
		href: '/dashboard/vm/win-2-gmktec/',
		icon: 'cast',
		status: 'live',
		statusNote: 'Stream, keyboard, mouse and pad',
	},
];

export type GameOpsView =
	| 'loading'
	| 'unauthenticated'
	| 'checking'
	| 'denied'
	| 'staff';

// The staff flag arrives after the session does, so a signed-in user is
// 'checking' until the staff check has answered.
export function gameOpsView(
	authState: 'loading' | 'authenticated' | 'unauthenticated',
	isStaff: boolean,
	tone: string,
	staffSettled = false,
): GameOpsView {
	if (authState !== 'authenticated') return authState;
	if (isStaff) return 'staff';
	if (staffSettled) return 'denied';
	return tone === 'loading' || tone === 'auth' ? 'checking' : 'denied';
}

const POLL_MS = 30_000;

export interface GameOpsDeps {
	token: () => Promise<string | null>;
	fleet: (token: string) => Promise<FleetReading>;
	now: () => number;
}

const liveDeps: GameOpsDeps = { token: sessionToken, fleet: (t) => loadFleet(t), now: () => Date.now() };

// The panel is HTML from AstroGameOpsPanel with every state already written
// and hidden; this unhides the one the auth stores select, and fills the
// roster once that is staff.
export function bindGameOps(root: HTMLElement, deps: GameOpsDeps = liveDeps): () => void {
	const $ = finder(root);
	const views = Array.from(
		root.querySelectorAll<HTMLElement>('[data-go-view]'),
	);
	let games: Game[] | null = null;
	let at = 0;
	let error: string | null = null;
	let busy = false;
	let disposed = false;
	let view: GameOpsView = 'loading';

	const paintFleet = () => {
		const s = games && summarize(games);
		const unknown = !games && !!error;
		const stats = statValues(s, unknown);
		for (const { id } of STATS) {
			const el = $<HTMLElement>(`[data-go-stat="${id}"]`);
			if (!el) continue;
			setText(el, stats[id].value);
			el.toggleAttribute('data-tone', !!stats[id].tone);
			if (stats[id].tone) el.dataset['tone'] = stats[id].tone;
			setText($(`[data-go-stat-note="${id}"]`), stats[id].note);
		}
		const body = $('[data-go-rows]');
		if (body) setRows(body, rowsHtml(games, unknown));
		const v = s ? verdict(s) : null;
		const pill = $<HTMLElement>('[data-go-verdict]');
		if (pill && v) pill.dataset['tone'] = v.tone;
		setText(pill, v?.label ?? (unknown ? 'Unknown' : '…'));
		setText($('[data-go-verdict-title]'), v?.title ?? (unknown ? 'The games could not be read' : 'Asking the cluster…'));
		setText($('[data-go-verdict-text]'), v?.text ?? '');
		setText($('[data-go-updated]'), at ? `Updated ${clock(at)}` : '…');
		const note = $<HTMLElement>('[data-go-error]');
		if (note) note.hidden = !error;
		setText(
			$('[data-go-error-text]'),
			error ? `Could not read the game servers (${error}).${games ? ' Showing the last answer.' : ''}` : '',
		);
		const btn = $<HTMLButtonElement>('[data-go-refresh]');
		if (btn) btn.disabled = busy || view !== 'staff';
	};

	const load = async () => {
		if (busy || disposed || view !== 'staff') return;
		busy = true;
		paintFleet();
		try {
			const token = await deps.token();
			if (!token) throw new Error('could not read your session');
			const reading = await deps.fleet(token);
			if (disposed || (view as GameOpsView) !== 'staff') return;
			games = shapeGames(reading, deps.now());
			at = deps.now();
			error = null;
		} catch (e) {
			error = e instanceof Error ? e.message : 'failed';
		} finally {
			busy = false;
			if (!disposed) paintFleet();
		}
	};

	const paint = () => {
		const was = view;
		view = gameOpsView(
			homeService.$authState.get(),
			homeService.$isStaff.get(),
			$auth.get().tone,
			homeService.$staffSettled.get(),
		);
		if (view === 'denied' || view === 'unauthenticated') {
			document.documentElement.removeAttribute('data-staff-hint');
			games = null;
		}
		for (const el of views) el.hidden = el.dataset['goView'] !== view;
		root.dataset['goState'] = view;
		if (view === 'staff' && was !== 'staff') void load();
	};

	const onClick = (e: MouseEvent) => {
		if ((e.target as Element).closest('[data-go-refresh], [data-go-retry]')) void load();
	};
	root.addEventListener('click', onClick);

	const unlisten = listen(
		[
			homeService.$authState,
			homeService.$isStaff,
			homeService.$staffSettled,
			$auth,
		],
		scheduler(paint),
	);
	paintFleet();
	paint();
	void homeService.initAuth();

	const timer = window.setInterval(() => {
		if (document.visibilityState === 'visible') void load();
	}, POLL_MS);

	return () => {
		disposed = true;
		unlisten();
		root.removeEventListener('click', onClick);
		window.clearInterval(timer);
	};
}
