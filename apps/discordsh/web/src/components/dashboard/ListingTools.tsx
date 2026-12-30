import { useCallback, useEffect, useState } from 'react';
import {
	badgeUrl,
	botStatsUrl,
	fillDays,
	getHook,
	LANGUAGES,
	listingStats,
	putHook,
	setLanguage,
	type Hook,
	type OwnedListing,
	type StatsDay,
} from '@/lib/servers/ownerApi';
import { toast } from '@/lib/toast';

const DAYS = 30;
const METRICS = [
	{ key: 'views', label: 'Views' },
	{ key: 'joins', label: 'Joins' },
	{ key: 'votes', label: 'Votes' },
	{ key: 'bumps', label: 'Bumps' },
] as const;

const dayLabel = new Intl.DateTimeFormat('en', {
	month: 'short',
	day: 'numeric',
	timeZone: 'UTC',
});

function when(iso: string): string {
	return new Date(iso).toLocaleString('en', {
		dateStyle: 'medium',
		timeStyle: 'short',
	});
}

export function LanguageSelect({ listing }: { listing: OwnedListing }) {
	const [value, setValue] = useState(listing.language ?? '');
	const [saving, setSaving] = useState(false);
	const selectId = `db-lang-${listing.listing_id}`;

	const change = useCallback(
		async (next: string) => {
			const before = value;
			setValue(next);
			setSaving(true);
			const res = await setLanguage(listing.listing_id, next || null);
			setSaving(false);
			if (res.success) {
				const label = LANGUAGES.find((l) => l.code === next)?.label;
				toast(
					label ? `Language set to ${label}.` : 'Language cleared.',
					'success',
				);
			} else {
				setValue(before);
				toast(res.message ?? 'Saving failed.', 'error');
			}
		},
		[listing.listing_id, value],
	);

	return (
		<span className="db-lang">
			<label htmlFor={selectId}>Language</label>
			<select
				id={selectId}
				value={value}
				disabled={saving}
				onChange={(e) => void change(e.target.value)}>
				<option value="">Not set</option>
				{LANGUAGES.map((l) => (
					<option key={l.code} value={l.code}>
						{l.label}
					</option>
				))}
			</select>
		</span>
	);
}

function Bars({
	label,
	days,
	metric,
}: {
	label: string;
	days: StatsDay[];
	metric: (typeof METRICS)[number]['key'];
}) {
	const values = days.map((d) => d[metric]);
	const total = values.reduce((a, b) => a + b, 0);
	const peak = Math.max(0, ...values);
	const peakDay = days[values.indexOf(peak)];
	const w = 6;
	const gap = 2;
	const h = 36;
	const width = days.length * (w + gap) - gap;
	const summary =
		total === 0
			? `${label}: none in the last ${DAYS} days`
			: `${label}: ${total} in the last ${DAYS} days, most on ${dayLabel.format(new Date(peakDay!.day))} (${peak})`;

	return (
		<figure className="db-metric" data-db-metric={metric}>
			<figcaption>
				<span>{label}</span>
				<strong>{total.toLocaleString('en')}</strong>
			</figcaption>
			<svg
				role="img"
				aria-label={summary}
				viewBox={`0 0 ${width} ${h}`}
				width="100%"
				height={h}
				preserveAspectRatio="none">
				<line
					x1="0"
					x2={width}
					y1={h - 0.5}
					y2={h - 0.5}
					className="db-axis"
				/>
				{days.map((d, i) => {
					const v = d[metric];
					const bh =
						peak === 0
							? 0
							: Math.max(v > 0 ? 2 : 0, (v / peak) * (h - 2));
					return (
						<rect
							key={d.day}
							x={i * (w + gap)}
							y={h - bh}
							width={w}
							height={bh}
							rx={1}>
							<title>{`${dayLabel.format(new Date(d.day))}: ${v}`}</title>
						</rect>
					);
				})}
			</svg>
		</figure>
	);
}

export function StatsPanel({ listingId }: { listingId: string }) {
	const [days, setDays] = useState<StatsDay[] | 'loading' | 'unavailable'>(
		'loading',
	);

	useEffect(() => {
		let live = true;
		void listingStats(listingId, DAYS).then((res) => {
			if (live)
				setDays(res === 'unavailable' ? res : fillDays(res, DAYS));
		});
		return () => {
			live = false;
		};
	}, [listingId]);

	if (days === 'loading') return <p className="db-quiet">Loading stats…</p>;
	if (days === 'unavailable')
		return <p className="db-quiet">Stats are not available yet.</p>;
	return (
		<div className="db-stats" data-db-stats>
			<p className="db-quiet">Last {DAYS} days, by UTC day.</p>
			<div className="db-metrics">
				{METRICS.map((m) => (
					<Bars
						key={m.key}
						label={m.label}
						days={days}
						metric={m.key}
					/>
				))}
			</div>
		</div>
	);
}

function Copy({
	text,
	label,
	what,
}: {
	text: string;
	label: string;
	what: string;
}) {
	const [done, setDone] = useState(false);
	return (
		<button
			type="button"
			className="db-btn db-btn-small"
			onClick={() => {
				const clip = navigator.clipboard;
				(clip ? clip.writeText(text) : Promise.reject(new Error()))
					.then(() => {
						setDone(true);
						toast(`${what} copied.`, 'success');
						setTimeout(() => setDone(false), 1500);
					})
					.catch(() =>
						toast(
							'Could not copy. Select it and copy it by hand.',
							'error',
						),
					);
			}}>
			{done ? 'Copied' : label}
		</button>
	);
}

export function HookPanel({ listing }: { listing: OwnedListing }) {
	const [hook, setHook] = useState<Hook | 'loading' | 'unavailable'>(
		'loading',
	);
	const [url, setUrl] = useState('');
	const [shown, setShown] = useState(false);
	const [busy, setBusy] = useState(false);
	const inputId = `db-hook-${listing.listing_id}`;

	const load = useCallback(async () => {
		const res = await getHook(listing.listing_id);
		setHook(res);
		if (res !== 'unavailable') setUrl(res.webhook_url ?? '');
	}, [listing.listing_id]);

	useEffect(() => {
		void load();
	}, [load]);

	const save = useCallback(
		async (rotate: boolean) => {
			setBusy(true);
			// Rotating keeps the saved URL, not one half-typed in the box.
			const target =
				rotate && typeof hook === 'object'
					? hook.webhook_url
					: url.trim() || null;
			const res = await putHook(listing.listing_id, target, rotate);
			setBusy(false);
			if (res.success)
				toast(
					rotate
						? 'New secret made. Update it wherever you check it.'
						: target
							? 'Webhook saved.'
							: 'Webhook removed.',
					'success',
				);
			else toast(res.message ?? 'Saving failed.', 'error');
			if (res.success) await load();
		},
		[listing.listing_id, url, hook, load],
	);

	if (hook === 'loading') return <p className="db-quiet">Loading webhook…</p>;
	if (hook === 'unavailable')
		return <p className="db-quiet">Vote webhooks are not available yet.</p>;

	const isBot = listing.kind === 'bot';
	return (
		<div className="db-hook" data-db-hook>
			<p className="db-quiet">
				Every vote is sent here. A Discord webhook URL gets a chat
				message naming the voter; any other https URL gets a JSON POST{' '}
				<code>
					{
						'{"type":"vote","listing_id","kind","user","month_votes","at"}'
					}
				</code>{' '}
				with the header <code>Authorization: &lt;secret&gt;</code>, so
				you can tell it came from discord.sh.{' '}
				<a href="/servers/webhooks/">More</a>
			</p>
			<form
				className="db-hook-row"
				onSubmit={(e) => {
					e.preventDefault();
					void save(false);
				}}>
				<label htmlFor={inputId} className="db-sr">
					Webhook URL
				</label>
				<input
					id={inputId}
					type="url"
					inputMode="url"
					placeholder="https://discord.com/api/webhooks/…"
					value={url}
					onChange={(e) => setUrl(e.target.value)}
					className="db-input"
				/>
				<button
					type="submit"
					className="db-btn db-btn-primary"
					disabled={busy}>
					Save
				</button>
			</form>

			<div className="db-secret">
				<span>Secret</span>
				<code data-db-secret>
					{shown ? hook.secret : '•'.repeat(16)}
				</code>
				<button
					type="button"
					className="db-btn db-btn-small"
					aria-pressed={shown}
					onClick={() => setShown((s) => !s)}>
					{shown ? 'Hide' : 'Show'}
				</button>
				<Copy text={hook.secret} label="Copy" what="Secret" />
				<button
					type="button"
					className="db-btn db-btn-small"
					disabled={busy}
					onClick={() => void save(true)}>
					Rotate
				</button>
			</div>

			<p className="db-quiet" data-db-delivery>
				{hook.last_at
					? `Last delivery ${when(hook.last_at)}: ${
							hook.last_status
								? `HTTP ${hook.last_status}`
								: 'no answer'
						}.`
					: 'Nothing delivered yet.'}
				{hook.failures > 0 &&
					(hook.failures >= 50
						? ' Stopped after 50 failures in a row. Save the webhook again to resume.'
						: ` ${hook.failures} failed in a row; delivery stops at 50.`)}
			</p>

			{isBot && (
				<div className="db-snippet">
					<p className="db-quiet">
						Post your server count with the same secret:
					</p>
					<pre>
						<code>{`curl -X POST ${botStatsUrl(listing.listing_id)} \\
  -H 'Authorization: <secret>' \\
  -H 'Content-Type: application/json' \\
  -d '{"server_count": 1234}'`}</code>
					</pre>
				</div>
			)}
		</div>
	);
}

export function BadgePanel({
	listing,
	href,
}: {
	listing: OwnedListing;
	href: string;
}) {
	const src = badgeUrl(listing.listing_id);
	const page = `https://discord.sh${href}`;
	const markdown = `[![discord.sh votes](${src})](${page})`;
	const html = `<a href="${page}"><img src="${src}" alt="discord.sh votes"></a>`;
	return (
		<div className="db-badge" data-db-badge>
			<p className="db-quiet">
				Votes this month as a badge, for a README or a website.
			</p>
			<img
				src={new URL(src).pathname}
				alt="Vote badge preview"
				height={20}
				onError={(e) => (e.currentTarget.hidden = true)}
			/>
			<div className="db-snippet">
				<code>{markdown}</code>
				<Copy text={markdown} label="Copy Markdown" what="Markdown" />
			</div>
			<div className="db-snippet">
				<code>{html}</code>
				<Copy text={html} label="Copy HTML" what="HTML" />
			</div>
		</div>
	);
}
