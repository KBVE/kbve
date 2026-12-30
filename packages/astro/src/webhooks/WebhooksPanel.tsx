import { useCallback, useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from 'react';
import {
	WEBHOOK_EVENTS,
	WebhooksUnavailable,
	type Webhook,
	type WebhookDelivery,
	type WebhookEvent,
	type WebhooksClient,
} from './client';
import { describeRpcError } from '../rpcErrors';

const eventLabel = (t: Webhook['types'][number] | WebhookDelivery['type']) =>
	t === '*'
		? 'Every event'
		: t === 'ping'
			? 'Test event'
			: (WEBHOOK_EVENTS.find((x) => x.type === t)?.label ?? t);

const when = (iso: string) => new Date(iso).toLocaleString();

function outcome(d: WebhookDelivery, active: boolean): string {
	if (d.status === 'delivered') return 'Delivered';
	if (d.status === 'failed') return 'Failed';
	if (d.status === 'sending') return 'Sending';
	// The deliverer skips endpoints that are off.
	if (!active) return 'Paused';
	return d.attempt > 0 ? `Retrying after ${when(d.next_at)}` : 'Queued';
}

function answer(d: WebhookDelivery): string | null {
	if (d.response_status !== null) return `HTTP ${d.response_status}`;
	return d.status === 'failed' || (d.status === 'pending' && d.attempt > 0) ? 'No response' : null;
}

/** One endpoint's recent deliveries, read again whenever the endpoint is. */
function DeliveryLog({ id, client, endpoint }: { id: string; client: WebhooksClient; endpoint: Webhook }) {
	const [rows, setRows] = useState<WebhookDelivery[] | null>(null);
	const [error, setError] = useState<string | null>(null);
	const latest = useRef(0);

	const load = useCallback(async () => {
		const turn = ++latest.current;
		try {
			const next = await client.deliveries(endpoint.id);
			if (turn !== latest.current) return;
			setRows(next);
			setError(null);
		} catch (err) {
			if (turn === latest.current) setError(describeRpcError(err, 'load the deliveries'));
		}
	}, [client, endpoint]);

	useEffect(() => {
		void load();
		return () => {
			latest.current++;
		};
	}, [load]);

	return (
		<div id={id} className="kbve-hooks__log" role="region" aria-label={`Deliveries to ${endpoint.url}`}>
			{error && (
				<p className="kbve-keys__error" role="alert">
					{error}
				</p>
			)}
			{rows === null ? (
				!error && <p className="kbve-keys__empty">Loading deliveries…</p>
			) : rows.length === 0 ? (
				<p className="kbve-keys__empty">No deliveries yet.</p>
			) : (
				<ul className="kbve-keys__list">
					{rows.map((d) => (
						<li key={d.id} className="kbve-keys__item">
							<div className="kbve-keys__meta">
								<span>{eventLabel(d.type)}</span>
								<span>{outcome(d, endpoint.active)}</span>
								{answer(d) && <span>{answer(d)}</span>}
								{d.attempt > 1 && <span>{d.attempt} attempts</span>}
							</div>
							<time className="kbve-keys__meta" dateTime={d.created_at}>
								{when(d.created_at)}
							</time>
						</li>
					))}
				</ul>
			)}
			<div className="kbve-keys__confirm">
				<button type="button" className="kbve-keys__btn kbve-keys__btn--quiet" onClick={() => void load()}>
					Refresh
				</button>
			</div>
		</div>
	);
}

/**
 * Register, test, rotate and remove webhook endpoints, and read their
 * deliveries. It speaks the API keys panel's class vocabulary (kbve-keys__*), so a site that styles one styles
 * both; the root also carries kbve-hooks for anything specific. Renders
 * nothing until the database has events.
 */
export function WebhooksPanel({
	client,
	header,
	className,
}: {
	client: WebhooksClient;
	header?: ReactNode;
	className?: string;
}) {
	const [hooks, setHooks] = useState<Webhook[] | null>(null);
	const [available, setAvailable] = useState(true);
	const [error, setError] = useState<string | null>(null);
	const [loadError, setLoadError] = useState<string | null>(null);
	const [note, setNote] = useState<string | null>(null);
	const [url, setUrl] = useState('');
	const [picked, setPicked] = useState<WebhookEvent[]>(['mail.message.received']);
	const [busy, setBusy] = useState(false);
	const [secret, setSecret] = useState<{ url: string; value: string } | null>(null);
	const [copied, setCopied] = useState(false);
	const [confirming, setConfirming] = useState<string | null>(null);
	const [opened, setOpened] = useState<string[]>([]);
	const uid = useId();

	const load = useCallback(async () => {
		try {
			setHooks(await client.list());
			setLoadError(null);
		} catch (err) {
			if (err instanceof WebhooksUnavailable) setAvailable(false);
			else setLoadError(describeRpcError(err, 'load your webhooks'));
		}
	}, [client]);

	useEffect(() => {
		void load();
	}, [load]);

	const run = async (work: () => Promise<void>, failure: string) => {
		setBusy(true);
		setError(null);
		setNote(null);
		try {
			await work();
			await load();
		} catch (err) {
			const e = err as { code?: string };
			setError(
				e?.code === '23514'
					? 'Use a full https:// address with no username or password in it.'
					: describeRpcError(err, failure),
			);
		} finally {
			setBusy(false);
		}
	};

	const create = (e: FormEvent) => {
		e.preventDefault();
		const target = url.trim();
		if (!target || !picked.length || busy) return;
		void run(async () => {
			const made = await client.create(target, picked);
			setSecret({ url: made.url, value: made.secret });
			setCopied(false);
			setUrl('');
		}, 'add the endpoint');
	};

	const copy = async () => {
		if (!secret) return;
		try {
			await navigator.clipboard.writeText(secret.value);
			setCopied(true);
		} catch {
			setCopied(false);
		}
	};

	if (!available) return null;

	const health = (h: Webhook) =>
		!h.active
			? 'Off'
			: h.last_at === null
				? 'No deliveries yet'
				: h.last_status !== null && h.last_status >= 200 && h.last_status < 300
					? `Last delivery ${h.last_status}`
					: `Failing (${h.failures})`;

	return (
		<div className={['kbve-keys', 'kbve-hooks', className].filter(Boolean).join(' ')}>
			{header}

			{secret && (
				<div className="kbve-keys__made" role="status">
					<p className="kbve-keys__made-note">
						Signing secret for <strong>{secret.url}</strong>. Copy it now; it will not be shown again.
					</p>
					<div className="kbve-keys__made-row">
						<code className="kbve-keys__secret">{secret.value}</code>
						<button type="button" className="kbve-keys__btn" onClick={copy}>
							{copied ? 'Copied' : 'Copy secret'}
						</button>
						<button type="button" className="kbve-keys__btn kbve-keys__btn--quiet" onClick={() => setSecret(null)}>
							Done
						</button>
					</div>
				</div>
			)}

			<form className="kbve-keys__form" onSubmit={create}>
				<label className="kbve-keys__field">
					<span>Endpoint URL</span>
					<input
						type="url"
						value={url}
						onChange={(e) => setUrl(e.target.value)}
						placeholder="https://example.com/hooks/herbmail"
						required
					/>
				</label>
				<fieldset className="kbve-keys__scopes">
					<legend>Send</legend>
					{WEBHOOK_EVENTS.map((ev) => (
						<label key={ev.type} className="kbve-keys__scope">
							<input
								type="checkbox"
								checked={picked.includes(ev.type)}
								onChange={(e) =>
									setPicked((p) => (e.target.checked ? [...p, ev.type] : p.filter((x) => x !== ev.type)))
								}
							/>
							{ev.label}
						</label>
					))}
				</fieldset>
				<button
					type="submit"
					className="kbve-keys__btn kbve-keys__btn--primary"
					disabled={busy || !url.trim() || !picked.length}>
					{busy ? 'Working…' : 'Add endpoint'}
				</button>
			</form>

			{error && (
				<p className="kbve-keys__error" role="alert">
					{error}
				</p>
			)}
			{note && (
				<p className="kbve-keys__empty" role="status">
					{note}
				</p>
			)}

			{hooks === null && loadError ? (
				<div className="kbve-keys__confirm" role="alert">
					<span className="kbve-keys__error">{loadError}</span>
					<button type="button" className="kbve-keys__btn" onClick={() => void load()}>
						Retry
					</button>
				</div>
			) : hooks === null ? (
				<p className="kbve-keys__empty">Loading your webhooks…</p>
			) : hooks.length === 0 ? (
				<p className="kbve-keys__empty">No endpoints yet.</p>
			) : (
				<ul className="kbve-keys__list">
					{hooks.map((h) => (
						<li key={h.id} className="kbve-keys__item">
							<div className="kbve-keys__meta">
								<code>{h.url}</code>
								<span>{h.types.map(eventLabel).join(', ')}</span>
								<span>{health(h)}</span>
							</div>
							{confirming === h.id ? (
								<div className="kbve-keys__confirm">
									<span>Delete this endpoint? Deliveries to it stop.</span>
									<button
										type="button"
										className="kbve-keys__btn kbve-keys__btn--danger"
										disabled={busy}
										onClick={() =>
											void run(async () => {
												await client.remove(h.id);
												setConfirming(null);
											}, 'delete the endpoint')
										}>
										Delete
									</button>
									<button
										type="button"
										className="kbve-keys__btn kbve-keys__btn--quiet"
										onClick={() => setConfirming(null)}>
										Keep
									</button>
								</div>
							) : (
								<div className="kbve-keys__confirm">
									<button
										type="button"
										className="kbve-keys__btn kbve-keys__btn--quiet"
										aria-expanded={opened.includes(h.id)}
										aria-controls={opened.includes(h.id) ? `${uid}-${h.id}` : undefined}
										onClick={() =>
											setOpened((o) => (o.includes(h.id) ? o.filter((x) => x !== h.id) : [...o, h.id]))
										}>
										Deliveries
									</button>
									<button
										type="button"
										className="kbve-keys__btn kbve-keys__btn--quiet"
										disabled={busy}
										onClick={() =>
											void run(async () => {
												await client.test(h.id);
												setNote('Test event queued. It should arrive within a few seconds.');
											}, 'send a test')
										}>
										Send test
									</button>
									<button
										type="button"
										className="kbve-keys__btn kbve-keys__btn--quiet"
										disabled={busy}
										onClick={() =>
											void run(async () => {
												const value = await client.rotate(h.id);
												if (value) {
													setSecret({ url: h.url, value });
													setCopied(false);
												}
											}, 'rotate the secret')
										}>
										New secret
									</button>
									<button
										type="button"
										className="kbve-keys__btn kbve-keys__btn--quiet"
										disabled={busy}
										onClick={() =>
											void run(async () => {
												await client.update(h.id, h.url, h.types, !h.active);
											}, 'change the endpoint')
										}>
										{h.active ? 'Turn off' : 'Turn on'}
									</button>
									<button
										type="button"
										className="kbve-keys__btn kbve-keys__btn--quiet"
										onClick={() => setConfirming(h.id)}>
										Delete
									</button>
								</div>
							)}
							{opened.includes(h.id) && (
								<DeliveryLog id={`${uid}-${h.id}`} client={client} endpoint={h} />
							)}
						</li>
					))}
				</ul>
			)}
		</div>
	);
}

export default WebhooksPanel;
