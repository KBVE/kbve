import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useStore } from '@nanostores/react';
import { $auth, openModal, addToast } from '@kbve/astro';
import {
	AlertTriangle,
	ArrowLeft,
	Inbox,
	Loader2,
	Mail,
	Send,
} from 'lucide-react';
import {
	mail,
	describeMailError,
	threadCursorOf,
	MailError,
	type Cursor,
	type MailboxStats,
	type ThreadDetail,
	type ThreadRow,
} from '../../lib/mail';

const SIGNIN_MODAL = 'signin';
const PAGE = 20;

const SURFACE = 'var(--sl-color-gray-6, #1c1c1e)';
const HAIRLINE = 'rgba(255,255,255,0.08)';
const ACCENT = 'var(--sl-color-text-accent, #22d3ee)';
const MUTED = 'var(--sl-color-gray-3, #71717a)';

export default function ReactMailbox() {
	const auth = useStore($auth);
	const signedIn = auth.tone === 'auth';

	const [box, setBox] = useState<MailboxStats | null>(null);
	const [threads, setThreads] = useState<ThreadRow[]>([]);
	const [cursor, setCursor] = useState<Cursor | null>(null);
	const [more, setMore] = useState(false);
	const [loading, setLoading] = useState(true);
	const [failure, setFailure] = useState<string | null>(null);
	const [openId, setOpenId] = useState<string | null>(null);

	useEffect(() => {
		if (!signedIn) {
			setLoading(false);
			return;
		}
		let cancelled = false;

		(async () => {
			setLoading(true);
			setFailure(null);
			try {
				// Together: the address is what the page is about, and a list
				// with no address above it reads as somebody else's mail.
				const [stats, page] = await Promise.all([
					mail.mailbox(),
					mail.threads({ limit: PAGE }),
				]);
				if (cancelled) return;
				setBox(stats);
				setThreads(page.threads);
				setMore(page.threads.length >= PAGE);
				setCursor(
					page.threads.length
						? threadCursorOf(page.threads[page.threads.length - 1])
						: null,
				);
			} catch (err) {
				if (!cancelled) setFailure(describeMailError(err));
			} finally {
				if (!cancelled) setLoading(false);
			}
		})();

		return () => {
			cancelled = true;
		};
	}, [signedIn, auth.id]);

	const loadMore = useCallback(async () => {
		if (!cursor || !more) return;
		try {
			const page = await mail.threads({ limit: PAGE, cursor });
			setThreads((prev) => [...prev, ...page.threads]);
			setMore(page.threads.length >= PAGE);
			if (page.threads.length) {
				setCursor(threadCursorOf(page.threads[page.threads.length - 1]));
			}
		} catch (err) {
			addToast({
				id: `mail-more-${Date.now()}`,
				message: describeMailError(err),
				severity: 'error',
				duration: 4000,
			});
		}
	}, [cursor, more]);

	if (auth.tone === 'loading' || loading) {
		return (
			<Centered>
				<Loader2 size={28} className="animate-spin" style={{ color: MUTED }} />
			</Centered>
		);
	}

	if (!signedIn) {
		return (
			<Centered>
				<Mail size={44} style={{ color: MUTED }} />
				<p className="text-sm" style={{ color: 'var(--sl-color-gray-2, #a1a1aa)' }}>
					Sign in to read your mail
				</p>
				<button
					type="button"
					onClick={() => openModal(SIGNIN_MODAL)}
					className="rounded-lg px-4 py-2 text-sm font-medium transition-opacity hover:opacity-90"
					style={{ backgroundColor: 'var(--sl-color-accent, #0ea5e9)', color: '#fff' }}>
					Sign In
				</button>
			</Centered>
		);
	}

	if (failure) {
		return (
			<Centered>
				<AlertTriangle size={40} style={{ color: MUTED }} />
				<p className="max-w-sm text-center text-sm" style={{ color: 'var(--sl-color-gray-2, #a1a1aa)' }}>
					{failure}
				</p>
			</Centered>
		);
	}

	if (openId) {
		return <Thread id={openId} onBack={() => setOpenId(null)} />;
	}

	return (
		<div className="mx-auto w-full max-w-3xl px-4 pb-16">
			<Address box={box} />

			{threads.length === 0 ? (
				<div className="flex flex-col items-center gap-3 py-20">
					<Inbox size={40} style={{ color: MUTED }} />
					<p className="text-sm" style={{ color: MUTED }}>
						Nothing here yet.
					</p>
				</div>
			) : (
				<ul className="flex flex-col gap-2">
					{threads.map((t) => (
						<li key={t.thread_id}>
							<button
								type="button"
								onClick={() => setOpenId(t.thread_id)}
								className="w-full rounded-xl px-4 py-3 text-left transition-colors hover:bg-white/5 focus-visible:outline-none focus-visible:ring-2"
								style={{
									backgroundColor: SURFACE,
									border: `1px solid ${HAIRLINE}`,
								}}>
								<div className="flex items-baseline justify-between gap-3">
									<span
										className="truncate text-sm font-semibold"
										style={{ color: 'var(--sl-color-white, #e2e8f0)' }}>
										{t.subject || '(no subject)'}
									</span>
									<time
										className="shrink-0 text-[11px]"
										style={{ color: MUTED }}
										dateTime={t.last_activity}>
										{when(t.last_activity)}
									</time>
								</div>
								<p className="mt-1 truncate text-xs" style={{ color: MUTED }}>
									{t.participants.join(', ')}
									{t.message_count > 1 ? ` · ${t.message_count}` : ''}
								</p>
								{t.last_snippet && (
									<p
										className="mt-1 truncate text-xs"
										style={{ color: 'var(--sl-color-gray-2, #a1a1aa)' }}>
										{t.last_snippet}
									</p>
								)}
								{t.has_failure && (
									<span
										className="mt-2 inline-flex items-center gap-1 text-[11px]"
										style={{ color: '#f59e0b' }}>
										<AlertTriangle size={12} /> a message in this thread did not send
									</span>
								)}
							</button>
						</li>
					))}
				</ul>
			)}

			{more && (
				<button
					type="button"
					onClick={loadMore}
					className="mx-auto mt-4 block rounded-lg px-4 py-2 text-sm transition-colors hover:bg-white/10"
					style={{ border: `1px solid ${HAIRLINE}`, color: MUTED }}>
					Load more
				</button>
			)}
		</div>
	);
}

function Address({ box }: { box: MailboxStats | null }) {
	// The address is the whole point of the integration, so it is the first
	// thing on the page rather than a detail in a settings screen.
	return (
		<header className="py-6">
			<p className="text-[11px] uppercase tracking-widest" style={{ color: MUTED }}>
				Your address
			</p>
			<p className="mt-1 break-all font-mono text-lg" style={{ color: ACCENT }}>
				{box?.address ?? (box?.username ? `${box.username}@herbmail.com` : 'not set yet')}
			</p>
			{!box?.address && (
				<p className="mt-2 text-xs" style={{ color: MUTED }}>
					Pick a username on kbve.com and it becomes your address here.
				</p>
			)}
			{box && (
				<p className="mt-2 text-xs" style={{ color: MUTED }}>
					{box.inbound} received · {box.outbound} sent · {box.sent_24h}/{box.daily_cap} today
				</p>
			)}
		</header>
	);
}

function Thread({ id, onBack }: { id: string; onBack: () => void }) {
	const [detail, setDetail] = useState<ThreadDetail | null>(null);
	const [failure, setFailure] = useState<string | null>(null);
	const [reply, setReply] = useState('');
	const [sending, setSending] = useState(false);
	const box = useRef<HTMLTextAreaElement>(null);

	const load = useCallback(async () => {
		try {
			setDetail(await mail.thread(id));
		} catch (err) {
			setFailure(describeMailError(err));
		}
	}, [id]);

	useEffect(() => {
		load();
	}, [load]);

	// The API only lets you write to someone who has written to you, so the
	// recipient is the thread's other party rather than a field to fill in.
	const last = detail?.messages[detail.messages.length - 1] ?? null;
	const to = useMemo(() => {
		if (!last) return null;
		return last.direction === 'in' ? last.from_addr : last.to_addr;
	}, [last]);

	const send = useCallback(async () => {
		if (!to || !reply.trim() || sending) return;
		setSending(true);
		try {
			await mail.send({
				to,
				subject: detail?.subject ? `Re: ${strip(detail.subject)}` : 'Re:',
				body: reply,
				in_reply_to: last?.message_id ?? null,
			});
			setReply('');
			addToast({
				id: `mail-sent-${Date.now()}`,
				message: 'Sent',
				severity: 'success',
				duration: 3000,
			});
			await load();
		} catch (err) {
			addToast({
				id: `mail-send-${Date.now()}`,
				message: describeMailError(err),
				severity: 'error',
				duration: 6000,
			});
			if (err instanceof MailError && err.reason === 'signed_out') {
				openModal(SIGNIN_MODAL);
			}
		} finally {
			setSending(false);
		}
	}, [to, reply, sending, detail, last, load]);

	if (failure) {
		return (
			<Centered>
				<AlertTriangle size={40} style={{ color: MUTED }} />
				<p className="text-sm" style={{ color: 'var(--sl-color-gray-2, #a1a1aa)' }}>
					{failure}
				</p>
				<BackButton onBack={onBack} />
			</Centered>
		);
	}

	if (!detail) {
		return (
			<Centered>
				<Loader2 size={28} className="animate-spin" style={{ color: MUTED }} />
			</Centered>
		);
	}

	return (
		<div className="mx-auto w-full max-w-3xl px-4 pb-16">
			<div className="flex items-center gap-3 py-5">
				<BackButton onBack={onBack} />
				<h1
					className="min-w-0 flex-1 truncate text-base font-semibold"
					style={{ color: 'var(--sl-color-white, #e2e8f0)' }}>
					{detail.subject || '(no subject)'}
				</h1>
			</div>

			<ol className="flex flex-col gap-3">
				{detail.messages.map((m) => (
					<li
						key={m.id}
						className="rounded-xl px-4 py-3"
						style={{
							backgroundColor: SURFACE,
							border: `1px solid ${HAIRLINE}`,
							// An outbound message is indented, so a thread reads
							// as a conversation rather than as a log.
							marginInlineStart: m.direction === 'out' ? '2rem' : undefined,
						}}>
						<div className="flex items-baseline justify-between gap-3">
							<span className="truncate text-xs font-medium" style={{ color: ACCENT }}>
								{m.direction === 'in' ? m.from_addr : `to ${m.to_addr ?? 'unknown'}`}
							</span>
							<time className="shrink-0 text-[11px]" style={{ color: MUTED }} dateTime={m.received_at}>
								{when(m.sent_at ?? m.received_at)}
							</time>
						</div>
						<p
							className="mt-2 whitespace-pre-wrap break-words text-sm"
							style={{ color: 'var(--sl-color-gray-2, #a1a1aa)' }}>
							{/* Text only. The HTML part is remote markup from an
							    arbitrary sender, and nothing here is a sanitizer. */}
							{m.body.text ?? '(no text part)'}
						</p>
						{m.body_truncated && (
							<p className="mt-1 text-[11px]" style={{ color: MUTED }}>
								truncated
							</p>
						)}
						{m.body.attachments.length > 0 && (
							<p className="mt-2 text-[11px]" style={{ color: MUTED }}>
								{m.body.attachments.length} attachment
								{m.body.attachments.length === 1 ? '' : 's'} (not downloadable here yet)
							</p>
						)}
						{m.error && (
							<p className="mt-2 text-[11px]" style={{ color: '#f59e0b' }}>
								{m.error}
							</p>
						)}
					</li>
				))}
			</ol>

			{to && (
				<div className="mt-5">
					<label htmlFor="mail-reply" className="text-xs" style={{ color: MUTED }}>
						Reply to {to}
					</label>
					<textarea
						id="mail-reply"
						ref={box}
						value={reply}
						onChange={(e) => setReply(e.target.value)}
						rows={4}
						className="mt-1.5 w-full resize-y rounded-xl px-3 py-2 text-sm focus-visible:outline-none focus-visible:ring-2"
						style={{
							backgroundColor: SURFACE,
							border: `1px solid ${HAIRLINE}`,
							color: 'var(--sl-color-white, #e2e8f0)',
						}}
					/>
					<button
						type="button"
						onClick={send}
						disabled={sending || !reply.trim()}
						className="mt-2 inline-flex items-center gap-2 rounded-lg px-4 py-2 text-sm font-medium transition-opacity disabled:cursor-not-allowed disabled:opacity-40"
						style={{ backgroundColor: 'var(--sl-color-accent, #0ea5e9)', color: '#fff' }}>
						{sending ? <Loader2 size={15} className="animate-spin" /> : <Send size={15} />}
						{sending ? 'Sending' : 'Send'}
					</button>
				</div>
			)}
		</div>
	);
}

function BackButton({ onBack }: { onBack: () => void }) {
	return (
		<button
			type="button"
			onClick={onBack}
			className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-full transition-colors hover:bg-white/10 focus-visible:outline-none focus-visible:ring-2"
			style={{ color: 'var(--sl-color-gray-2, #a1a1aa)' }}
			aria-label="Back to the mailbox">
			<ArrowLeft size={18} />
		</button>
	);
}

function Centered({ children }: { children: React.ReactNode }) {
	return (
		<div
			className="flex flex-col items-center justify-center gap-4 px-4"
			style={{ minHeight: '70dvh' }}>
			{children}
		</div>
	);
}

/** `Re: Re: x` on every reply is how a thread's subject becomes unreadable. */
function strip(subject: string): string {
	return subject.replace(/^(re:\s*)+/i, '').trim();
}

function when(iso: string): string {
	const then = new Date(iso);
	if (Number.isNaN(then.getTime())) return '';
	const mins = Math.round((Date.now() - then.getTime()) / 60000);
	if (mins < 1) return 'now';
	if (mins < 60) return `${mins}m`;
	if (mins < 60 * 24) return `${Math.round(mins / 60)}h`;
	if (mins < 60 * 24 * 7) return `${Math.round(mins / (60 * 24))}d`;
	return then.toLocaleDateString();
}
