import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from 'react';
import {
	API_KEY_SCOPES,
	ApiKeysUnavailable,
	type ApiKey,
	type ApiKeyScope,
	type ApiKeysClient,
	type NewApiKey,
} from './client';
import { describeRpcError } from '../rpcErrors';

/**
 * Create, list and revoke KBVE API keys. Unstyled on purpose: class names
 * are `kbve-keys__*` and each site styles them in its own voice. Renders
 * nothing until the database has keys, so a site can ship it first.
 */
export function ApiKeysPanel({
	client,
	scopes = API_KEY_SCOPES.filter((s) => !s.staff).map((s) => s.scope),
	defaultScopes = ['mail:read'],
	header,
	className,
}: {
	client: ApiKeysClient;
	/** Which scopes this site offers. */
	scopes?: ApiKeyScope[];
	defaultScopes?: ApiKeyScope[];
	/** Shown above the panel, and only when keys exist, so a site's card
	 * title never sits over nothing. */
	header?: ReactNode;
	/** Extra classes on the root, e.g. to make the panel a site's card. */
	className?: string;
}) {
	const [keys, setKeys] = useState<ApiKey[] | null>(null);
	const [available, setAvailable] = useState(true);
	const [error, setError] = useState<string | null>(null);
	const [loadError, setLoadError] = useState<string | null>(null);
	const [name, setName] = useState('');
	const [picked, setPicked] = useState<ApiKeyScope[]>(defaultScopes);
	const [busy, setBusy] = useState(false);
	const [made, setMade] = useState<NewApiKey | null>(null);
	const [copied, setCopied] = useState(false);
	const [confirming, setConfirming] = useState<string | null>(null);

	const load = useCallback(async () => {
		try {
			setKeys(await client.list());
			setLoadError(null);
		} catch (err) {
			if (err instanceof ApiKeysUnavailable) setAvailable(false);
			else setLoadError(describeRpcError(err, 'load your keys'));
		}
	}, [client]);

	useEffect(() => {
		void load();
	}, [load]);

	const create = async (e: FormEvent) => {
		e.preventDefault();
		const label = name.trim();
		if (!label || !picked.length || busy) return;
		setBusy(true);
		setError(null);
		try {
			const key = await client.create(label, picked);
			setMade(key);
			setCopied(false);
			setName('');
			await load();
		} catch (err) {
			setError(describeRpcError(err, 'create the key'));
		} finally {
			setBusy(false);
		}
	};

	const revoke = async (id: string) => {
		setBusy(true);
		setError(null);
		try {
			await client.revoke(id);
			setConfirming(null);
			if (made?.id === id) setMade(null);
			await load();
		} catch (err) {
			setError(describeRpcError(err, 'revoke the key'));
		} finally {
			setBusy(false);
		}
	};

	const copy = async () => {
		if (!made) return;
		try {
			await navigator.clipboard.writeText(made.key);
			setCopied(true);
		} catch {
			setCopied(false);
		}
	};

	if (!available) return null;

	const label = (s: ApiKeyScope) => API_KEY_SCOPES.find((x) => x.scope === s)?.label ?? s;
	const when = (iso: string | null) => (iso ? new Date(iso).toLocaleDateString() : 'never');

	return (
		<div className={className ? `kbve-keys ${className}` : 'kbve-keys'}>
			{header}
			{made && (
				<div className="kbve-keys__made" role="status">
					<p className="kbve-keys__made-note">
						Copy <strong>{made.name}</strong> now. It will not be shown again.
					</p>
					<div className="kbve-keys__made-row">
						<code className="kbve-keys__secret">{made.key}</code>
						<button type="button" className="kbve-keys__btn" onClick={copy}>
							{copied ? 'Copied' : 'Copy key'}
						</button>
						<button type="button" className="kbve-keys__btn kbve-keys__btn--quiet" onClick={() => setMade(null)}>
							Done
						</button>
					</div>
				</div>
			)}

			<form className="kbve-keys__form" onSubmit={create}>
				<label className="kbve-keys__field">
					<span>Name</span>
					<input
						value={name}
						onChange={(e) => setName(e.target.value)}
						maxLength={64}
						placeholder="My agent"
						required
					/>
				</label>
				<fieldset className="kbve-keys__scopes">
					<legend>Allowed to</legend>
					{scopes.map((s) => (
						<label key={s} className="kbve-keys__scope">
							<input
								type="checkbox"
								checked={picked.includes(s)}
								onChange={(e) =>
									setPicked((p) => (e.target.checked ? [...p, s] : p.filter((x) => x !== s)))
								}
							/>
							{label(s)}
						</label>
					))}
				</fieldset>
				<button type="submit" className="kbve-keys__btn kbve-keys__btn--primary" disabled={busy || !name.trim() || !picked.length}>
					{busy ? 'Working…' : 'Create key'}
				</button>
			</form>

			{error && (
				<p className="kbve-keys__error" role="alert">
					{error}
				</p>
			)}

			{keys === null && loadError ? (
				<div className="kbve-keys__confirm" role="alert">
					<span className="kbve-keys__error">{loadError}</span>
					<button type="button" className="kbve-keys__btn" onClick={() => void load()}>
						Retry
					</button>
				</div>
			) : keys === null ? (
				<p className="kbve-keys__empty">Loading your keys…</p>
			) : keys.length === 0 ? (
				<p className="kbve-keys__empty">No keys yet.</p>
			) : (
				<ul className="kbve-keys__list">
					{keys.map((k) => (
						<li key={k.id} className="kbve-keys__item">
							<div className="kbve-keys__meta">
								<strong>{k.name}</strong>
								<code>kbve_{k.key_id}_…</code>
								<span>{k.scopes.map(label).join(', ')}</span>
								<span>Last used {when(k.last_used_at)}</span>
							</div>
							{confirming === k.id ? (
								<div className="kbve-keys__confirm">
									<span>Revoke {k.name}? Anything using it stops working.</span>
									<button type="button" className="kbve-keys__btn kbve-keys__btn--danger" disabled={busy} onClick={() => revoke(k.id)}>
										Revoke
									</button>
									<button type="button" className="kbve-keys__btn kbve-keys__btn--quiet" onClick={() => setConfirming(null)}>
										Keep
									</button>
								</div>
							) : (
								<button type="button" className="kbve-keys__btn kbve-keys__btn--quiet" onClick={() => setConfirming(k.id)}>
									Revoke
								</button>
							)}
						</li>
					))}
				</ul>
			)}
		</div>
	);
}

export default ApiKeysPanel;
