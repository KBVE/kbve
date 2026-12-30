import { useEffect, useState } from 'react';
import { Bind, useScope, useScopeState } from '@/lib/scope';
import { authBridge, initSupa } from '@/lib/supa';
import {
	LOBBIES_URL,
	LOOK_EVERY_MS,
	REASONS,
	report,
	rooms,
	type Apps,
	type Reason,
	type Reported,
	type Room,
} from '@/lib/lobbies';

const TOLD: Record<Reported, string> = {
	sent: 'Reported. Thank you; a person reads every report.',
	again: 'You have reported this host already today, or sent several reports this hour.',
	signin: 'Sign in to report a host.',
	failed: 'The report did not reach the game server. Try again shortly.',
};

/** Signed in through the site, since a page has no Steam ticket to vouch for who is reporting. */
function Report({ room }: { room: Room }) {
	const [reason, setReason] = useState<Reason>('harassment');
	const [sending, setSending] = useState(false);
	const [told, setTold] = useState<Reported | null>(null);

	const send = async () => {
		setSending(true);
		const token = await initSupa()
			.then(() => authBridge.getSession())
			.then((session) => session?.access_token ?? null)
			.catch(() => null);
		setTold(token ? await report(token, room, reason) : 'signin');
		setSending(false);
	};

	return (
		<details className="ri-lobbies__report">
			<summary>Report host</summary>
			{told === 'sent' ? (
				<p role="status">{TOLD.sent}</p>
			) : (
				<div className="ri-lobbies__report-form">
					<label>
						Reason
						<select value={reason} onChange={(event) => setReason(event.target.value as Reason)}>
							{REASONS.map((it) => (
								<option key={it.id} value={it.id}>
									{it.label}
								</option>
							))}
						</select>
					</label>
					<button type="button" disabled={sending} onClick={send}>
						Send report
					</button>
					{told && (
						<p role="status">
							{told === 'signin' ? <a href="/auth/login/">{TOLD.signin}</a> : TOLD[told]}
						</p>
					)}
				</div>
			)}
		</details>
	);
}

type Seen = { state: 'loading' | 'ready' | 'empty' | 'error'; rows: Room[]; stale: boolean };

export default function ReactLobbies({ demo, full }: Apps) {
	const { anchor, root } = useScope();
	const [seen, setSeen] = useState<Seen>({ state: 'loading', rows: [], stale: false });

	useEffect(() => {
		let gone = false;
		const look = async () => {
			// A tab in the background asks nobody; the next look on return is soon enough.
			if (document.hidden) return;
			try {
				const response = await fetch(LOBBIES_URL, { cache: 'no-store', signal: AbortSignal.timeout(5000) });
				if (!response.ok) throw new Error(`the door answered ${response.status}`);
				const rows = rooms(await response.json(), { demo, full });
				if (!gone) setSeen({ state: rows.length ? 'ready' : 'empty', rows, stale: false });
			} catch {
				// Rooms already shown stay, marked as the last look, rather than
				// blinking out for one missed answer.
				if (!gone) setSeen((was) => (was.rows.length ? { ...was, stale: true } : { state: 'error', rows: [], stale: false }));
			}
		};
		look();
		const every = window.setInterval(look, LOOK_EVERY_MS);
		const back = () => {
			if (!document.hidden) look();
		};
		document.addEventListener('visibilitychange', back);
		return () => {
			gone = true;
			window.clearInterval(every);
			document.removeEventListener('visibilitychange', back);
		};
	}, [demo, full]);

	useScopeState(root, { state: seen.state, stale: seen.stale ? 'yes' : 'no' });

	return (
		<>
			{anchor}
			<Bind root={root} name="rows">
				{seen.rows.map((room) => (
					<li className="ri-lobbies__row" key={room.key}>
						<div className="ri-lobbies__who">
							<h3 className="ri-lobbies__host">{room.host}</h3>
							{room.world && <p className="ri-lobbies__world">{room.world}</p>}
						</div>
						<dl className="ri-lobbies__facts">
							<div>
								<dt>Seats</dt>
								<dd>{room.full ? `${room.seats}, full` : room.seats}</dd>
							</div>
							<div>
								<dt>Room</dt>
								<dd>{room.started ? 'Started' : 'Gathering'}</dd>
							</div>
							<div>
								<dt>Build</dt>
								<dd>{room.build === 'demo' ? 'Demo' : 'Full game'}</dd>
							</div>
							<div>
								<dt>Opened</dt>
								<dd>{room.age}</dd>
							</div>
						</dl>
						<a className="ri-lobbies__join" href={room.join}>
							Join in Steam
						</a>
						<Report room={room} />
					</li>
				))}
			</Bind>
		</>
	);
}
