import { useCallback, useEffect, useState } from 'react';
import { useSession } from '@kbve/astro';
import { initSupa, getSupa } from '@/lib/supa';

type Board = {
	online: number;
	host: string;
	petscii_port: number;
	ansi_port: number;
};

type Phase = 'idle' | 'sending' | 'confirm' | 'linked' | 'error';

async function getToken(): Promise<string | null> {
	try {
		await initSupa();
		const result = await getSupa()
			.getSession()
			.catch(() => null);
		return result?.session?.access_token ?? null;
	} catch {
		return null;
	}
}

function normalize(raw: string): string {
	return raw
		.toUpperCase()
		.replace(/[^0-9A-Z]/g, '')
		.slice(0, 8);
}

function format(code: string): string {
	return code.length > 4 ? `${code.slice(0, 4)}-${code.slice(4)}` : code;
}

export default function ReactBbsClaim() {
	const { ready, authenticated, username } = useSession();
	const [board, setBoard] = useState<Board | null>(null);
	const [code, setCode] = useState('');
	const [phase, setPhase] = useState<Phase>('idle');
	const [message, setMessage] = useState('');
	const [sshKey, setSshKey] = useState<string | null>(null);
	const [rememberKey, setRememberKey] = useState(false);

	useEffect(() => {
		let live = true;
		fetch('/api/v1/bbs/status')
			.then((r) => (r.ok ? r.json() : null))
			.then((data) => {
				if (live && data) setBoard(data as Board);
			})
			.catch(() => undefined);
		return () => {
			live = false;
		};
	}, []);

	const post = useCallback(
		async (path: string, body: object): Promise<Response | null> => {
			const token = await getToken();
			if (!token) {
				setPhase('error');
				setMessage('Session expired — sign in again.');
				return null;
			}
			try {
				return await fetch(path, {
					method: 'POST',
					headers: {
						'Content-Type': 'application/json',
						Authorization: `Bearer ${token}`,
					},
					body: JSON.stringify(body),
				});
			} catch {
				setPhase('error');
				setMessage('Network error — try again.');
				return null;
			}
		},
		[],
	);

	const fail = useCallback((res: Response, body: { error?: string } | null) => {
		setPhase('error');
		setMessage(
			res.status === 429
				? 'Too many attempts — wait a minute.'
				: (body?.error ?? 'That code is unknown or expired.'),
		);
	}, []);

	const redeem = useCallback(
		async (normalized: string, remember: boolean) => {
			setPhase('sending');
			setMessage('');
			const res = await post('/api/v1/bbs/claim', {
				code: normalized,
				remember_key: remember,
			});
			if (!res) return;
			const body = await res.json().catch(() => null);
			if (!res.ok) return fail(res, body);
			const saved = body?.ssh_key;
			setPhase('linked');
			setCode('');
			setSshKey(null);
			setRememberKey(false);
			setMessage(
				saved === 'saved' || saved === 'already'
					? 'Terminal signed in, and its SSH key now signs you in.'
					: saved === 'full'
						? 'Terminal signed in. Five SSH keys are already saved; forget them under Account on the BBS to add this one.'
						: saved === 'failed'
							? 'Terminal signed in, but the SSH key could not be saved.'
							: 'Terminal signed in. Head back to the BBS.',
			);
		},
		[post, fail],
	);

	const submit = useCallback(
		async (event: React.FormEvent) => {
			event.preventDefault();
			const normalized = normalize(code);
			if (normalized.length < 6) {
				setPhase('error');
				setMessage('Enter the full code shown on the terminal.');
				return;
			}
			if (phase === 'confirm') {
				return redeem(normalized, rememberKey);
			}
			setPhase('sending');
			setMessage('');
			const res = await post('/api/v1/bbs/claim/inspect', {
				code: normalized,
			});
			if (!res) return;
			const body = await res.json().catch(() => null);
			// A board too old to inspect answers with a bare 404.
			if (res.status === 404 && !body?.error) {
				return redeem(normalized, false);
			}
			if (!res.ok) return fail(res, body);
			const key: string | null = body?.ssh_key ?? null;
			if (!key) {
				return redeem(normalized, false);
			}
			setSshKey(key);
			setRememberKey(false);
			setPhase('confirm');
		},
		[code, phase, rememberKey, post, fail, redeem],
	);

	if (!ready) return null;

	const host = board?.host ?? 'bbs.kbve.com';
	const petscii = board?.petscii_port ?? 6400;
	const ansi = board?.ansi_port ?? 6401;

	return (
		<div className="bento-board bento-board--cols-2">
			<div className="bento-cell bento-stat bento-card bento-card--glass">
				<span className="bento-stat__value">{host}</span>
				<span className="bento-stat__label">
					{petscii} petscii · {ansi} ansi
				</span>
				<span className="bento-stat__detail bbs-line">
					{board ? (
						<>
							<span
								className="bento-live-dot"
								aria-hidden="true"
							/>
							{board.online} caller
							{board.online === 1 ? '' : 's'} online
						</>
					) : (
						'checking the line…'
					)}
				</span>
			</div>

			<div className="bento-cell bento-card bento-card--glass bbs-claim">
				{!authenticated ? (
					<>
						<p className="bbs-claim__lede">
							Sign in to link a terminal to your account.
						</p>
						<a
							className="bento-btn bento-btn--primary"
							href="/login/">
							Sign in
						</a>
					</>
				) : (
					<form className="bbs-claim__form" onSubmit={submit}>
						<label className="bento-eyebrow" htmlFor="bbs-code">
							Code shown on the terminal
						</label>
						<input
							id="bbs-code"
							className="bento-input bento-input--code"
							value={format(code)}
							onChange={(e) => {
								setCode(
									normalize(
										(e.target as HTMLInputElement).value,
									),
								);
								if (phase === 'confirm') {
									setPhase('idle');
									setSshKey(null);
								}
							}}
							placeholder="K7XP-42RM"
							autoComplete="off"
							spellCheck={false}
							inputMode="text"
						/>
						<p className="bento-note bento-note--muted">
							Only enter a code from a terminal you are using
							yourself. Whoever shows you a code is signed in as
							you once you enter it.
						</p>
						{phase === 'confirm' && sshKey ? (
							<label className="bento-note">
								<input
									type="checkbox"
									checked={rememberKey}
									onChange={(e) =>
										setRememberKey(
											(e.target as HTMLInputElement)
												.checked,
										)
									}
								/>{' '}
								Also let this SSH key sign in as{' '}
								{username ?? 'you'} from now on:{' '}
								<code>{sshKey}</code>. Tick only if it is your
								own key.
							</label>
						) : null}
						<button
							className="bento-btn bento-btn--primary"
							type="submit"
							disabled={phase === 'sending'}>
							{phase === 'sending' ? 'Linking…' : 'Link terminal'}
						</button>
						{message ? (
							<p
								className={
									phase === 'linked'
										? 'bento-note bento-note--ok'
										: 'bento-note bento-note--err'
								}>
								{message}
							</p>
						) : null}
						{username ? (
							<p className="bento-note bento-note--muted">
								signed in as {username}
							</p>
						) : null}
					</form>
				)}
			</div>
		</div>
	);
}
