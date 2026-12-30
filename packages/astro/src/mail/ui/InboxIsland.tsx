import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useStore } from '@nanostores/react';
import { $auth } from '@kbve/droid';
import { AlertCircle, MessagesSquare, Paperclip, PenLine } from 'lucide-react';
import {
	MailError,
	createMailClient,
	describeMailError,
	threadCursorOf,
	type Cursor,
	type MessageDetail as ThreadMessage,
	type ThreadDetail,
	type ThreadRow,
} from '../client';
import { Bind, useActions, usePick, useScope, useScopeState } from '../../scope';
import { REPLY_LIMIT_BYTES, UNDO_SECONDS, hasQuote, replyBytes, sizeLabel, stripQuote } from './compose';
import { MessageBody } from './MessageBody';

const PAGE = 50;
const STALE_MS = 30_000;
const POLL_MS = 60_000;

type Filter = 'all' | 'in' | 'out';
type SendResult = { ok: boolean; text: string } | null;

function fmtDate(iso: string): string {
	const d = new Date(iso);
	if (Number.isNaN(d.getTime())) return '';
	const sameDay = d.toDateString() === new Date().toDateString();
	return sameDay
		? d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })
		: d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
}

function fmtWhen(iso: string): string {
	const d = new Date(iso);
	if (Number.isNaN(d.getTime())) return '';
	const time = d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
	if (d.toDateString() === new Date().toDateString()) return `Today, ${time}`;
	const day = d.toLocaleDateString(undefined, { weekday: 'short', month: 'short', day: 'numeric' });
	return `${day}, ${time}`;
}

/// The mailbox owner is in almost every thread; showing their own address back
/// to them in the list carries no information.
/// Which heading a conversation sits under in the list.
function dayGroup(iso: string): string {
	const d = new Date(iso);
	if (Number.isNaN(d.getTime())) return 'Earlier';
	const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
	const days = Math.round((start(new Date()) - start(d)) / 86_400_000);
	if (days <= 0) return 'Today';
	if (days === 1) return 'Yesterday';
	if (days < 7) return 'This week';
	return 'Earlier';
}

function initial(addr: string): string {
	return addr.match(/[a-z0-9]/i)?.[0]?.toUpperCase() ?? '?';
}

function others(participants: string[], self: string | null): string {
	const rest = participants.filter(
		(p) => !self || p.toLowerCase() !== self.toLowerCase(),
	);
	const list = rest.length > 0 ? rest : participants;
	return list.join(', ') || '(unknown)';
}

/// Quote what is being answered, the way every mail client does, so the reply
/// still reads as a reply once it leaves this thread and lands in a client that
/// knows nothing about it.
function quoted(msg: ThreadMessage | null): string {
	if (!msg) return '';
	const body = (msg.body.text ?? '').trim();
	if (!body) return '';
	const when = new Date(msg.sent_at ?? msg.received_at).toLocaleString();
	const lines = body.split('\n').slice(0, 200);
	return `\n\nOn ${when}, ${msg.from_addr} wrote:\n${lines
		.map((l) => `> ${l}`)
		.join('\n')}\n`;
}

/// Replies must answer an inbound message: the send policy rejects anything
/// that is not a reply, and only an inbound message carries a parent to cite.
function lastInbound(thread: ThreadDetail | null): ThreadMessage | null {
	if (!thread) return null;
	for (let i = thread.messages.length - 1; i >= 0; i -= 1) {
		if (thread.messages[i].direction === 'in') return thread.messages[i];
	}
	return null;
}

function replySubject(subject: string | null): string {
	const s = (subject ?? '').trim();
	if (!s) return 'Re:';
	return /^re:/i.test(s) ? s : `Re: ${s}`;
}

function matches(row: ThreadRow, q: string): boolean {
	const hay = `${row.participants.join(' ')} ${row.subject ?? ''} ${row.last_snippet ?? ''}`;
	return hay.toLowerCase().includes(q);
}

/// Drafts outlive a refresh but not the tab: they hold unsent mail, and a
/// shared machine should not keep it.
const drafts = {
	get(id: string): string {
		try {
			return sessionStorage.getItem(`hm-draft:${id}`) ?? '';
		} catch {
			return '';
		}
	},
	set(id: string, text: string) {
		try {
			if (text.trim()) sessionStorage.setItem(`hm-draft:${id}`, text);
			else sessionStorage.removeItem(`hm-draft:${id}`);
		} catch {
			// storage blocked; the draft lives as long as the textarea
		}
	},
};

function hashThread(): string | null {
	const id = decodeURIComponent(location.hash.slice(1));
	return id || null;
}

export interface InboxIslandProps {
	/** Boots the site's session (its droid gateway). */
	initAuth: () => Promise<void>;
	/** The bearer for /mail: the session's access token. */
	getToken: () => Promise<string | null>;
}

/**
 * The inbox's behaviour, for any KBVE site. It renders no markup of its own:
 * Inbox.astro holds the static parts and this fills the data-bind slots, so a
 * site passes in only how it signs in. herbmail.com and kbve.com both mount it.
 */
export function InboxIsland({ initAuth, getToken }: InboxIslandProps) {
	const mail = useMemo(() => createMailClient({ getToken }), [getToken]);
	const { anchor, root } = useScope();
	const auth = useStore($auth);
	const [rows, setRows] = useState<ThreadRow[]>([]);
	const [loading, setLoading] = useState(false);
	const [loaded, setLoaded] = useState(false);
	const [loadError, setLoadError] = useState<string | null>(null);
	const [exhausted, setExhausted] = useState(false);
	const [filter, setFilter] = useState<Filter>('all');
	const [query, setQuery] = useState('');
	const [selectedId, setSelectedId] = useState<string | null>(() => hashThread());
	const [detail, setDetail] = useState<ThreadDetail | null>(null);
	const [detailLoading, setDetailLoading] = useState(false);
	const [self, setSelf] = useState<string | null>(null);
	const [copiedSelf, setCopiedSelf] = useState(false);
	const [composing, setComposing] = useState(false);
	const [sending, setSending] = useState(false);
	const [sendResult, setSendResult] = useState<SendResult>(null);
	const [queued, setQueued] = useState<number | null>(null);
	const [draftInfo, setDraftInfo] = useState({ bytes: 0, quote: false, kept: false });
	const pending = useRef<{ timer: ReturnType<typeof setInterval>; left: number } | null>(null);
	const selectedRef = useRef<string | null>(null);
	selectedRef.current = selectedId;
	const loadedAt = useRef(0);

	const el = useCallback(
		<T extends HTMLElement>(selector: string) => root?.querySelector<T>(selector) ?? null,
		[root],
	);

	useEffect(() => {
		initAuth().catch(() => {});
	}, []);

	useEffect(() => {
		if (auth.tone !== 'auth') return;
		let cancelled = false;
		mail.mailbox()
			.then((m) => {
				if (!cancelled) setSelf(m.address);
			})
			.catch(() => {});
		return () => {
			cancelled = true;
		};
	}, [auth.tone]);

	const load = useCallback(
		async (cursor?: Cursor | null, dir: Filter = filter) => {
			setLoading(true);
			setLoadError(null);
			try {
				const { threads } = await mail.threads({
					limit: PAGE,
					cursor,
					direction: dir === 'all' ? null : dir,
				});
				setRows((prev) => (cursor ? [...prev, ...threads] : threads));
				setExhausted(threads.length < PAGE);
				loadedAt.current = Date.now();
			} catch (err) {
				setLoadError(
					err instanceof MailError && err.status === 401
						? 'Your session ended. Sign in again.'
						: 'Could not load your mailbox. Refresh to try again.',
				);
			} finally {
				setLoading(false);
				setLoaded(true);
			}
		},
		[filter],
	);

	useEffect(() => {
		if (auth.tone === 'auth') void load(null, filter);
		if (auth.tone === 'anon') {
			setRows([]);
			setDetail(null);
			setSelectedId(null);
		}
	}, [auth.tone, filter, load]);

	// New mail arrives without a push channel, so the list refreshes when the
	// tab comes back and on a slow beat while it is watched. Only the first
	// page: a refresh must not drop older pages someone loaded on purpose.
	useEffect(() => {
		if (auth.tone !== 'auth') return;
		const refresh = () => {
			if (document.visibilityState !== 'visible') return;
			if (rows.length > PAGE || loading) return;
			if (Date.now() - loadedAt.current < STALE_MS) return;
			void load(null, filter);
		};
		const timer = window.setInterval(refresh, POLL_MS);
		document.addEventListener('visibilitychange', refresh);
		window.addEventListener('focus', refresh);
		return () => {
			window.clearInterval(timer);
			document.removeEventListener('visibilitychange', refresh);
			window.removeEventListener('focus', refresh);
		};
	}, [auth.tone, rows.length, loading, load, filter]);

	useEffect(() => {
		const want = selectedId ? `#${encodeURIComponent(selectedId)}` : '';
		if (location.hash !== want)
			history.replaceState(history.state, '', `${location.pathname}${location.search}${want}`);
	}, [selectedId]);

	useEffect(() => {
		const onHash = () => setSelectedId(hashThread());
		window.addEventListener('hashchange', onHash);
		return () => window.removeEventListener('hashchange', onHash);
	}, []);

	useEffect(() => {
		setComposing(false);
		setSendResult(null);
		if (!selectedId) {
			setDetail(null);
			return;
		}
		let cancelled = false;
		setDetailLoading(true);
		mail.thread(selectedId)
			.then((t) => {
				if (!cancelled) setDetail(t);
			})
			.catch(() => {
				if (!cancelled) setDetail(null);
			})
			.finally(() => {
				if (!cancelled) setDetailLoading(false);
			});
		return () => {
			cancelled = true;
		};
	}, [selectedId]);

	const visible = useMemo(() => {
		const q = query.trim().toLowerCase();
		return q ? rows.filter((r) => matches(r, q)) : rows;
	}, [rows, query]);

	// While the next thread loads, the last one is still in hand; nothing may
	// answer it from under the new selection.
	const replyTo = lastInbound(detail?.thread_id === selectedId ? detail : null);

	const openCompose = useCallback(
		(seed?: string) => {
			if (!detail || !replyTo) return;
			const box = el<HTMLTextAreaElement>('[data-draft]');
			if (!box) return;
			const saved = drafts.get(detail.thread_id);
			box.value = seed ?? (saved || quoted(replyTo));
			setDraftInfo({ bytes: replyBytes(box.value), quote: hasQuote(box.value), kept: Boolean(saved) });
			setSendResult(null);
			setComposing(true);
			requestAnimationFrame(() => {
				box.focus();
				box.setSelectionRange(0, 0);
				box.scrollTop = 0;
			});
		},
		[detail, replyTo, el],
	);

	const closeCompose = useCallback(() => {
		setComposing(false);
		requestAnimationFrame(() => el<HTMLElement>('[data-action="reply"]')?.focus());
	}, [el]);

	const sendNow = useCallback(
		async (out: { threadId: string; to: string; subject: string; body: string; inReplyTo: string | null }) => {
			setSending(true);
			setSendResult(null);
			try {
				await mail.send({ to: out.to, subject: out.subject, body: out.body, in_reply_to: out.inReplyTo });
				setSendResult({ ok: true, text: `Sent to ${out.to}.` });
				drafts.set(out.threadId, '');
				const box = el<HTMLTextAreaElement>('[data-draft]');
				if (box && selectedRef.current === out.threadId) box.value = '';
				setDraftInfo({ bytes: 0, quote: false, kept: false });
				setComposing(false);
				void load(null, filter);
				void mail.thread(out.threadId)
					.then((t) => {
						if (selectedRef.current === out.threadId) setDetail(t);
					})
					.catch(() => {});
			} catch (err) {
				setSendResult({ ok: false, text: describeMailError(err) });
				if (selectedRef.current === out.threadId) setComposing(true);
			} finally {
				setSending(false);
			}
		},
		[el, load, filter],
	);

	const undoSend = useCallback(() => {
		if (!pending.current) return;
		clearInterval(pending.current.timer);
		pending.current = null;
		setQueued(null);
		requestAnimationFrame(() => el<HTMLTextAreaElement>('[data-draft]')?.focus());
	}, [el]);

	// Send waits UNDO_SECONDS first, holding what was written at the press, so
	// a wrong line can still be taken back; moving to another thread does not
	// cancel it.
	const submitReply = useCallback(() => {
		if (pending.current) return undoSend();
		const box = el<HTMLTextAreaElement>('[data-draft]');
		if (!detail || !replyTo || sending || !box?.value.trim()) return;
		if (replyBytes(box.value) > REPLY_LIMIT_BYTES) {
			setSendResult({ ok: false, text: 'This reply is over 64 KB. Shorten it, or remove the quoted message.' });
			return;
		}
		const out = {
			threadId: detail.thread_id,
			to: replyTo.from_addr,
			subject: replySubject(detail.subject),
			body: box.value,
			inReplyTo: replyTo.message_id,
		};
		setSendResult(null);
		setQueued(UNDO_SECONDS);
		const timer = setInterval(() => {
			const p = pending.current;
			if (!p) return;
			p.left -= 1;
			if (p.left > 0) return setQueued(p.left);
			clearInterval(p.timer);
			pending.current = null;
			setQueued(null);
			void sendNow(out);
		}, 1000);
		pending.current = { timer, left: UNDO_SECONDS };
	}, [detail, replyTo, sending, el, sendNow, undoSend]);

	useEffect(() => {
		if (queued === null) return;
		const hold = (e: BeforeUnloadEvent) => e.preventDefault();
		window.addEventListener('beforeunload', hold);
		return () => window.removeEventListener('beforeunload', hold);
	}, [queued]);

	useEffect(() => () => {
		if (pending.current) clearInterval(pending.current.timer);
	}, []);

	useActions(root, {
		'copy-self': async () => {
			if (!self) return;
			try {
				await navigator.clipboard.writeText(self);
				setCopiedSelf(true);
				setTimeout(() => setCopiedSelf(false), 1500);
			} catch {
				// clipboard blocked; the address is on screen
			}
		},
		filter: (b) => setFilter(b.dataset.value as Filter),
		refresh: () => {
			if (!loading) void load(null, filter);
		},
		more: () => {
			if (!loading && rows.length) void load(threadCursorOf(rows[rows.length - 1]), filter);
		},
		back: () => setSelectedId(null),
		reply: () => openCompose(),
		cancel: () => (pending.current ? undoSend() : closeCompose()),
		send: () => submitReply(),
		unquote: () => {
			const box = el<HTMLTextAreaElement>('[data-draft]');
			if (!box || pending.current) return;
			box.value = stripQuote(box.value);
			if (detail) drafts.set(detail.thread_id, box.value);
			setDraftInfo((d) => ({ ...d, bytes: replyBytes(box.value), quote: false }));
			box.focus();
		},
	});

	usePick(root, 'filter', filter);

	useEffect(() => {
		const find = el<HTMLInputElement>('[data-find]');
		const box = el<HTMLTextAreaElement>('[data-draft]');
		if (!find || !box) return;
		const onFind = () => setQuery(find.value);
		const onDraft = () => {
			if (detail) drafts.set(detail.thread_id, box.value);
			setDraftInfo({ bytes: replyBytes(box.value), quote: hasQuote(box.value), kept: Boolean(box.value.trim()) });
		};
		const onBoxKey = (e: KeyboardEvent) => {
			if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
				e.preventDefault();
				submitReply();
			} else if (e.key === 'Escape') {
				e.preventDefault();
				if (pending.current) undoSend();
				else closeCompose();
			}
		};
		const onFindKey = (e: KeyboardEvent) => {
			if (e.key === 'Escape') {
				find.value = '';
				setQuery('');
				find.blur();
			} else if (e.key === 'Enter' || e.key === 'ArrowDown') {
				e.preventDefault();
				find.blur();
				if (visible[0]) setSelectedId(visible[0].thread_id);
			}
		};
		find.addEventListener('input', onFind);
		find.addEventListener('keydown', onFindKey);
		box.addEventListener('input', onDraft);
		box.addEventListener('keydown', onBoxKey);
		return () => {
			find.removeEventListener('input', onFind);
			find.removeEventListener('keydown', onFindKey);
			box.removeEventListener('input', onDraft);
			box.removeEventListener('keydown', onBoxKey);
		};
	}, [el, detail, submitReply, closeCompose, undoSend, visible]);

	// Turn headers stick just under the thread's own sticky head, whose height
	// changes when a long subject wraps.
	useEffect(() => {
		const pane = el<HTMLElement>('[data-scroll]');
		const head = pane?.querySelector<HTMLElement>('.hm-message-head');
		if (!pane || !head) return;
		const set = () => pane.style.setProperty('--hm-head-h', `${head.offsetHeight}px`);
		set();
		const ro = new ResizeObserver(set);
		ro.observe(head);
		return () => ro.disconnect();
	}, [el, root]);

	// Mail clients open a conversation at its newest turn: that is the one a
	// reply answers, and the docked bar would otherwise cover it.
	useEffect(() => {
		if (!detail || detailLoading) return;
		const pane = el<HTMLElement>('[data-scroll]');
		if (pane) pane.scrollTop = pane.scrollHeight;
	}, [detail, detailLoading, composing, el]);

	// Skipped whenever focus is in a field, so typing never moves the
	// selection out from under a draft.
	useEffect(() => {
		if (auth.tone !== 'auth') return;
		const onKey = (e: KeyboardEvent) => {
			const t = e.target as HTMLElement | null;
			if (t?.tagName === 'INPUT' || t?.tagName === 'TEXTAREA' || t?.isContentEditable) return;
			if (e.metaKey || e.ctrlKey || e.altKey) return;

			if (e.key === '/') {
				e.preventDefault();
				el<HTMLInputElement>('[data-find]')?.focus();
				return;
			}
			if (e.key === 'Escape' && selectedId) {
				e.preventDefault();
				setSelectedId(null);
				return;
			}
			if (e.key === 'r' && replyTo && !composing) {
				e.preventDefault();
				openCompose();
				return;
			}
			const down = e.key === 'ArrowDown' || e.key === 'j';
			const up = e.key === 'ArrowUp' || e.key === 'k';
			if ((!down && !up) || visible.length === 0) return;
			e.preventDefault();
			const at = visible.findIndex((r) => r.thread_id === selectedId);
			const next = down
				? Math.min(at < 0 ? 0 : at + 1, visible.length - 1)
				: Math.max(at < 0 ? 0 : at - 1, 0);
			setSelectedId(visible[next].thread_id);
		};
		window.addEventListener('keydown', onKey);
		return () => window.removeEventListener('keydown', onKey);
	}, [auth.tone, visible, selectedId, replyTo, composing, openCompose, el]);

	useEffect(() => {
		const send = el<HTMLButtonElement>('[data-send]');
		if (send) send.disabled = sending || (queued === null && draftInfo.bytes > REPLY_LIMIT_BYTES);
		const box = el<HTMLTextAreaElement>('[data-draft]');
		if (box) box.readOnly = queued !== null || sending;
		el<HTMLElement>('[data-action="refresh"] svg')?.classList.toggle('hm-spin', loading);
	}, [el, sending, loading, queued, draftInfo.bytes]);

	// Until the session settles, keep what the page painted from its guess;
	// a spinner in between is the flicker.
	const state =
		auth.tone === 'loading' ? (root?.dataset.state ?? 'loading') : auth.tone === 'auth' ? 'ready' : 'anon';
	const list = loadError
		? 'error'
		: !loaded
			? 'loading'
			: rows.length === 0
				? loading
					? 'loading'
					: 'empty'
				: visible.length === 0
					? 'nomatch'
					: 'ok';
	const detailState = !selectedId
		? 'none'
		: detailLoading
			? 'loading'
			: detail
				? 'open'
				: 'missing';
	useScopeState(root, {
		state,
		list,
		more: !exhausted && rows.length > 0 && !query ? 'yes' : 'no',
		detail: detailState,
		compose: !replyTo ? 'none' : composing ? 'on' : 'off',
		sent: !sendResult ? 'none' : sendResult.ok ? 'ok' : 'error',
		queued: queued === null ? 'no' : 'yes',
		quote: draftInfo.quote && queued === null ? 'yes' : 'no',
		size: draftInfo.bytes > REPLY_LIMIT_BYTES ? 'over' : draftInfo.bytes > REPLY_LIMIT_BYTES * 0.8 ? 'near' : 'ok',
		kept: draftInfo.kept && queued === null ? 'yes' : 'no',
	});

	const participants = detail
		? others(
				Array.from(
					new Set(
						detail.messages.flatMap((m) =>
							[m.from_addr, m.to_addr].filter((a): a is string => Boolean(a)),
						),
					),
				),
				self,
			)
		: '';

	return (
		<>
			{anchor}
			<Bind root={root} name="self">{self}</Bind>
			<Bind root={root} name="welcome-address">{self}</Bind>
			<Bind root={root} name="copy-self">{copiedSelf ? 'Copied' : 'Copy'}</Bind>
			<Bind root={root} name="list-error">{loadError}</Bind>
			<Bind root={root} name="empty-title">
				{filter === 'out' ? 'Nothing sent yet.' : 'Nothing here yet.'}
			</Bind>
			<Bind root={root} name="rows">
				{visible.map((row, i) => {
					const group = dayGroup(row.last_activity);
					const who = others(row.participants, self);
					return (
					<Fragment key={row.thread_id}>
					{(i === 0 || dayGroup(visible[i - 1].last_activity) !== group) && (
						<li className="hm-rows-day" role="presentation">{group}</li>
					)}
					<li>
						<button
							type="button"
							className={`hm-row ${row.thread_id === selectedId ? 'is-selected' : ''}`}
							aria-current={row.thread_id === selectedId ? 'true' : undefined}
							ref={
								row.thread_id === selectedId
									? (node) => node?.scrollIntoView({ block: 'nearest' })
									: undefined
							}
							onClick={() => setSelectedId(row.thread_id)}>
							<span className="hm-mono" aria-hidden="true">{initial(who)}</span>
							<span className="hm-row-main">
								<span className="hm-row-top">
									<span className="hm-row-who">{who}</span>
									<span className="hm-row-when">{fmtDate(row.last_activity)}</span>
								</span>
								<span className="hm-row-subject">
									<span className="hm-row-subject-text">
										{row.subject?.trim() || '(no subject)'}
									</span>
									{row.message_count > 1 && (
										<span
											className="hm-thread-count"
											title={`${row.message_count} messages`}
											aria-label={`${row.message_count} messages`}>
											<MessagesSquare size={14} aria-hidden="true" />
											{row.message_count}
										</span>
									)}
									{row.last_direction === 'out' && row.last_status === 'failed' && (
										<span className="tag tag--failed">Failed</span>
									)}
								</span>
								{row.last_snippet && (
									<span className="hm-row-snippet">
										{row.last_direction === 'out' && <span className="hm-row-you">You: </span>}
										{row.last_snippet}
									</span>
								)}
							</span>
						</button>
					</li>
					</Fragment>
					);
				})}
			</Bind>
			<Bind root={root} name="subject">{detail?.subject?.trim() || '(no subject)'}</Bind>
			<Bind root={root} name="meta">
				{detail && (
					<>
						<span>
							{detail.messages.length} {detail.messages.length === 1 ? 'message' : 'messages'}
						</span>
						<span>{participants}</span>
					</>
				)}
			</Bind>
			<Bind root={root} name="transcript">
				{detail?.messages.map((m) => (
					<li key={m.id} className={`hm-turn ${m.direction === 'out' ? 'is-out' : 'is-in'}`}>
						<div className="hm-turn-head">
							<span className="hm-turn-who">
								<span className="hm-mono hm-mono--small" aria-hidden="true">{initial(m.from_addr)}</span>
								{m.from_addr}
								{m.direction === 'out' && <span className="tag tag--out">You</span>}
								{m.direction === 'out' && m.sent_by === 'key' && (
									<span className="tag tag--out" title="Sent with an API key">
										Via agent
									</span>
								)}
							</span>
							<time
								className="hm-turn-when"
								dateTime={m.sent_at ?? m.received_at}
								title={new Date(m.sent_at ?? m.received_at).toLocaleString()}>
								{fmtWhen(m.sent_at ?? m.received_at)}
							</time>
						</div>

						{m.direction === 'out' && m.status === 'failed' && (
							<div className="hm-alert hm-alert-error hm-turn-error">
								<AlertCircle size={14} aria-hidden="true" />
								<span>{m.error || 'This reply was not delivered.'}</span>
								{replyTo && (
									<button
										type="button"
										className="hm-btn hm-btn-ghost hm-btn-tiny"
										onClick={() => openCompose(m.body.text ?? '')}>
										<PenLine size={14} aria-hidden="true" /> Edit and resend
									</button>
								)}
							</div>
						)}

						{m.body.attachments.length > 0 && (
							<ul className="hm-attachments">
								{m.body.attachments.map((a, i) => (
									<li key={i}>
										<Paperclip size={14} aria-hidden="true" />
										{a.name ?? 'attachment'}{' '}
										<span className="hm-muted">
											{a.content_type ?? ''} {Math.max(1, Math.round(a.size / 1024))} KB
										</span>
									</li>
								))}
							</ul>
						)}

						<MessageBody text={m.body.text} replyText={m.body.reply_text} html={m.body.html} truncated={m.body_truncated} />
					</li>
				))}
			</Bind>
			<Bind root={root} name="sent-ok">{sendResult?.ok ? sendResult.text : null}</Bind>
			<Bind root={root} name="sent-error">{sendResult && !sendResult.ok ? sendResult.text : null}</Bind>
			<Bind root={root} name="reply-to">{replyTo?.from_addr}</Bind>
			<Bind root={root} name="compose-to">{replyTo?.from_addr}</Bind>
			<Bind root={root} name="compose-subject">{detail ? replySubject(detail.subject) : null}</Bind>
			<Bind root={root} name="mod">{/mac|iphone|ipad/i.test(navigator.userAgent) ? '⌘' : 'Ctrl'}</Bind>
			<Bind root={root} name="send-label">{sending ? 'Sending…' : queued !== null ? `Undo (${queued})` : 'Send'}</Bind>
			<Bind root={root} name="draft-size">{sizeLabel(draftInfo.bytes)}</Bind>
		</>
	);
}

export default InboxIsland;
