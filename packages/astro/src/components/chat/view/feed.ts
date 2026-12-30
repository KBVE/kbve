import {
	$activeChannel,
	$activeMessages,
	$channels,
	$feedReset,
	$nick,
	findMessage,
	onMessage,
	type ChatMessage,
} from '../service';
import {
	dayKey,
	dayLabel,
	formatTime,
	nickColor,
	nickInitial,
} from '../lib/format';
import {
	$profiles,
	openProfile,
	prefetchProfiles,
	profileAvatar,
	profileKey,
	mention,
} from '../lib/profile';
import { replyTo, snippet } from '../lib/compose';
import { q, show, text } from '../lib/dom';

const GROUP_WINDOW_MS = 5 * 60 * 1000;
const URL_RE = /\bhttps?:\/\/[^\s<>"']+[^\s<>"'.,;:!?)\]]/g;

/** The last line appended, which decides whether the next one groups under it. */
interface Tail {
	day: string;
	nick: string;
	ts: number;
}

const isChat = (m: ChatMessage) => m.type === 'message' || m.type === 'event';

function el<K extends keyof HTMLElementTagNameMap>(
	tag: K,
	className: string,
	text?: string,
): HTMLElementTagNameMap[K] {
	const node = document.createElement(tag);
	node.className = className;
	if (text !== undefined) node.textContent = text;
	return node;
}

function paintAvatar(node: HTMLElement, nick: string, url: string): void {
	if (url) {
		const img = document.createElement('img');
		img.src = url;
		img.alt = '';
		img.loading = 'lazy';
		node.replaceChildren(img);
		node.style.background = '';
	} else {
		node.textContent = nickInitial(nick);
		node.style.background = nickColor(nick);
	}
}

function avatarNode(nick: string): HTMLElement {
	const known = $profiles.get()[profileKey(nick)];
	const node = el('button', 'kbve-chat__msg-avatar');
	node.type = 'button';
	node.dataset.nick = nick;
	node.dataset.avatarKey = profileKey(nick);
	node.setAttribute('aria-label', `Open ${nick}'s profile`);
	paintAvatar(node, nick, known ? profileAvatar(known) : '');
	return node;
}

function mentions(text: string, self: string): boolean {
	if (!self) return false;
	const name = self.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
	return new RegExp(`(^|[^\\w])@?${name}(?![\\w])`, 'i').test(text);
}

function appendText(target: HTMLElement, text: string): void {
	let last = 0;
	for (const m of text.matchAll(URL_RE)) {
		const at = m.index ?? 0;
		if (at > last) target.append(text.slice(last, at));
		const a = el('a', 'kbve-chat__msg-link', m[0]);
		a.href = m[0];
		a.target = '_blank';
		a.rel = 'ugc nofollow noopener noreferrer';
		target.append(a);
		last = at + m[0].length;
	}
	if (last < text.length) target.append(text.slice(last));
}

const ACTIONS: [action: string, label: string, path: string][] = [
	['reply', 'Reply', 'M9 14 4 9l5-5M4 9h10a6 6 0 0 1 6 6v4'],
	[
		'mention',
		'Mention',
		'M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0m0 0v1.5a2.5 2.5 0 0 0 5 0V12a9 9 0 1 0-3.5 7.1',
	],
	['copy', 'Copy text', 'M9 9h10v10H9zM5 15V5h10'],
];

function svgIcon(path: string): SVGSVGElement {
	const ns = 'http://www.w3.org/2000/svg';
	const svg = document.createElementNS(ns, 'svg');
	svg.setAttribute('viewBox', '0 0 24 24');
	svg.setAttribute('width', '16');
	svg.setAttribute('height', '16');
	svg.setAttribute('aria-hidden', 'true');
	const p = document.createElementNS(ns, 'path');
	p.setAttribute('d', path);
	p.setAttribute('fill', 'none');
	p.setAttribute('stroke', 'currentColor');
	p.setAttribute('stroke-width', '2');
	p.setAttribute('stroke-linecap', 'round');
	p.setAttribute('stroke-linejoin', 'round');
	svg.append(p);
	return svg;
}

function actionBar(msg: ChatMessage): HTMLElement {
	const bar = el('div', 'kbve-chat__msg-actions');
	for (const [action, label, path] of ACTIONS) {
		if (action === 'reply' && !msg.msgid) continue;
		const btn = el('button', 'kbve-chat__msg-action');
		btn.type = 'button';
		btn.dataset.action = action;
		btn.title = label;
		btn.setAttribute('aria-label', label);
		btn.append(svgIcon(path));
		bar.append(btn);
	}
	return bar;
}

function replyQuote(msg: ChatMessage): HTMLElement {
	const parent = findMessage(msg.channel, msg.replyTo!);
	const quote = el('button', 'kbve-chat__msg-reply');
	quote.type = 'button';
	quote.dataset.jump = msg.replyTo!;
	if (parent) {
		const who = el('span', 'kbve-chat__msg-reply-nick', `@${parent.nick}`);
		who.style.color = nickColor(parent.nick);
		quote.append(
			who,
			el('span', 'kbve-chat__msg-reply-text', snippet(parent.content)),
		);
	} else {
		quote.append(
			el('span', 'kbve-chat__msg-reply-text', 'Replying to an earlier message'),
		);
	}
	return quote;
}

function render(
	msg: ChatMessage,
	tail: Tail | null,
	self: string,
): { nodes: HTMLElement[]; tail: Tail } {
	const nodes: HTMLElement[] = [];
	const day = dayKey(msg.timestamp);
	const newDay = !tail || tail.day !== day;

	if (newDay) {
		const divider = el('div', 'kbve-chat__day');
		divider.setAttribute('role', 'separator');
		divider.append(el('span', 'kbve-chat__day-label', dayLabel(msg.timestamp)));
		nodes.push(divider);
	}

	if (!isChat(msg)) {
		const row = el('div', `kbve-chat__notice kbve-chat__notice--${msg.type}`);
		row.title = formatTime(msg.timestamp);
		row.append(el('span', 'kbve-chat__notice-text', msg.content));
		nodes.push(row);
		return { nodes, tail: { day, nick: '', ts: msg.timestamp } };
	}

	const grouped =
		!newDay &&
		!msg.eventTag &&
		!msg.replyTo &&
		tail!.nick === msg.nick &&
		msg.timestamp - tail!.ts < GROUP_WINDOW_MS;

	const row = el(
		'div',
		`kbve-chat__msg${grouped ? ' kbve-chat__msg--cont' : ''}${
			msg.type === 'event' ? ' kbve-chat__msg--event' : ''
		}`,
	);
	row.dataset.id = msg.id;
	if (msg.replyTo) row.classList.add('kbve-chat__msg--reply');
	if (msg.msgid) row.dataset.msgid = msg.msgid;
	const parent = msg.replyTo
		? findMessage(msg.channel, msg.replyTo)
		: undefined;
	if (
		msg.nick !== self &&
		(mentions(msg.content, self) || (!!self && parent?.nick === self))
	) {
		row.classList.add('kbve-chat__msg--mention');
	}

	const gutter = el('div', 'kbve-chat__msg-gutter');
	if (grouped) {
		gutter.append(
			el('time', 'kbve-chat__msg-hover-time', formatTime(msg.timestamp)),
		);
	} else {
		gutter.append(avatarNode(msg.nick));
	}

	const body = el('div', 'kbve-chat__msg-body');
	if (!grouped) {
		const head = el('div', 'kbve-chat__msg-head');
		const nick = el('button', 'kbve-chat__msg-nick', msg.nick);
		nick.type = 'button';
		nick.style.color = nickColor(msg.nick);
		nick.dataset.nick = msg.nick;
		if (msg.platform) nick.dataset.platform = msg.platform;
		head.append(nick);
		if (msg.platform && msg.platform !== 'irc') {
			head.append(el('span', 'kbve-chat__msg-tag', msg.platform));
		}
		if (msg.eventTag) {
			head.append(
				el(
					'span',
					'kbve-chat__msg-tag kbve-chat__msg-tag--event',
					msg.eventTag,
				),
			);
		}
		head.append(el('time', 'kbve-chat__msg-time', formatTime(msg.timestamp)));
		body.append(head);
	}

	if (msg.replyTo) body.prepend(replyQuote(msg));

	const content = el('div', 'kbve-chat__msg-content');
	appendText(content, msg.content);
	body.append(content);

	row.append(gutter, body, actionBar(msg));
	nodes.push(row);
	return { nodes, tail: { day, nick: msg.nick, ts: msg.timestamp } };
}

export function mountFeed(root: HTMLElement): void {
	const feed = q(root, 'feed');
	const welcome = q(root, 'welcome');
	const welcomeTitle = q(root, 'welcome-title');
	const welcomeTopic = q(root, 'welcome-topic');
	const jump = q<HTMLButtonElement>(root, 'jump');
	const jumpLabel = q(root, 'jump-label');
	let tail: Tail | null = null;
	let nearBottom = true;
	let unseen = 0;

	const setUnseen = (n: number) => {
		unseen = n;
		show(jump, n > 0);
		text(jumpLabel, `${n} new ${n === 1 ? 'message' : 'messages'}`);
	};

	const scrollToEnd = () => {
		feed.scrollTop = feed.scrollHeight;
		nearBottom = true;
		setUnseen(0);
	};

	const paintWelcome = () => {
		const channel = $activeChannel.get();
		text(welcomeTitle, `Welcome to ${channel}`);
		text(
			welcomeTopic,
			$channels.get().get(channel)?.topic ||
				`The start of ${channel} on this device.`,
		);
		feed.setAttribute('aria-label', `Messages in ${channel}`);
	};

	// Appends arrive through onMessage below; this rebuilds only when history
	// merges in or the channel changes.
	const rebuild = () => {
		const self = $nick.get();
		const frag = document.createDocumentFragment();
		frag.append(welcome);
		tail = null;
		const nicks = new Set<string>();
		for (const msg of $activeMessages.get()) {
			const out = render(msg, tail, self);
			frag.append(...out.nodes);
			tail = out.tail;
			if (isChat(msg)) nicks.add(msg.nick);
		}
		paintWelcome();
		feed.replaceChildren(frag);
		prefetchProfiles([...nicks]);
		scrollToEnd();
	};

	let last = '';
	const maybeRebuild = () => {
		const now = `${$activeChannel.get()}|${$feedReset.get()}`;
		if (now === last) return;
		last = now;
		rebuild();
	};
	maybeRebuild();
	$activeChannel.listen(maybeRebuild);
	$feedReset.listen(maybeRebuild);
	$channels.listen(paintWelcome);

	feed.addEventListener(
		'scroll',
		() => {
			nearBottom = feed.scrollHeight - feed.scrollTop - feed.clientHeight < 80;
			if (nearBottom && unseen) setUnseen(0);
		},
		{ passive: true },
	);
	jump.addEventListener('click', scrollToEnd);

	onMessage((msg) => {
		if (msg.channel !== $activeChannel.get()) return;
		const out = render(msg, tail, $nick.get());
		feed.append(...out.nodes);
		tail = out.tail;
		if (!isChat(msg)) return;
		prefetchProfiles([msg.nick]);
		if (nearBottom) feed.scrollTop = feed.scrollHeight;
		else setUnseen(unseen + 1);
	});

	$profiles.listen((value, _old, key) => {
		const known = key ? value[key] : null;
		const url = known ? profileAvatar(known) : '';
		if (!url) return;
		const hits = feed.querySelectorAll<HTMLElement>(
			`[data-avatar-key="${CSS.escape(key as string)}"]`,
		);
		for (const hit of hits) paintAvatar(hit, hit.dataset.nick ?? '', url);
	});

	feed.addEventListener('click', (e) => {
		const target = e.target as HTMLElement;
		const action = target.closest<HTMLElement>('[data-action]');
		if (action) {
			const id = action.closest<HTMLElement>('[data-id]')?.dataset.id;
			const msg = id ? findMessage($activeChannel.get(), id) : undefined;
			if (!msg) return;
			if (action.dataset.action === 'reply') replyTo(msg);
			else if (action.dataset.action === 'mention') mention(msg.nick);
			else if (action.dataset.action === 'copy') {
				void navigator.clipboard?.writeText(msg.content).then(() => {
					action.classList.add('kbve-chat__msg-action--done');
					setTimeout(
						() => action.classList.remove('kbve-chat__msg-action--done'),
						1200,
					);
				});
			}
			return;
		}
		const jumpTo = target.closest<HTMLElement>('[data-jump]');
		if (jumpTo?.dataset.jump) {
			const row = feed.querySelector<HTMLElement>(
				`[data-msgid="${CSS.escape(jumpTo.dataset.jump)}"]`,
			);
			if (!row) return;
			row.scrollIntoView({ block: 'center', behavior: 'smooth' });
			row.classList.remove('kbve-chat__msg--flash');
			void row.offsetWidth;
			row.classList.add('kbve-chat__msg--flash');
			return;
		}
		const hit = target.closest<HTMLElement>('[data-nick]');
		if (hit?.dataset.nick) {
			openProfile(hit.dataset.nick, hit.dataset.platform);
			return;
		}
		// Touch has no hover to reveal a line's actions, so a tap does.
		if (!matchMedia('(hover: none)').matches || target.closest('a')) return;
		const row = target.closest<HTMLElement>('.kbve-chat__msg');
		for (const open of feed.querySelectorAll('.kbve-chat__msg--actions')) {
			if (open !== row) open.classList.remove('kbve-chat__msg--actions');
		}
		row?.classList.toggle('kbve-chat__msg--actions');
	});
}
