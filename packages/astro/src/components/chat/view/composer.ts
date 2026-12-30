import { $avatarUrl } from '../auth';
import {
	$activeChannel,
	$connectionStatus,
	$nick,
	$typing,
	joinChannel,
	notifyTyping,
	partChannel,
	sendMessage,
} from '../service';
import { nickColor, nickInitial } from '../lib/format';
import { $mention } from '../lib/profile';
import { $replyTarget, clearReply, snippet } from '../lib/compose';
import { h, paintAvatar, q, show, text, watch } from '../lib/dom';

const encoder = new TextEncoder();

function typingText(nicks: string[]): string {
	if (nicks.length === 1) return `${nicks[0]} is typing`;
	if (nicks.length === 2) return `${nicks[0]} and ${nicks[1]} are typing`;
	if (nicks.length === 3)
		return `${nicks[0]}, ${nicks[1]} and ${nicks[2]} are typing`;
	return 'Several people are typing';
}

export function mountComposer(root: HTMLElement): void {
	const form = q<HTMLFormElement>(root, 'composer');
	const input = q<HTMLInputElement>(root, 'input');
	const send = q<HTMLButtonElement>(root, 'send');
	const avatar = q(root, 'composer-avatar');
	const typing = q(root, 'typing');
	const replying = q(root, 'replying');
	const replyNick = q(root, 'reply-nick');
	const replyText = q(root, 'reply-text');

	const activeReply = () => {
		const r = $replyTarget.get();
		return r && r.channel === $activeChannel.get() ? r : null;
	};

	const syncSend = () => {
		send.disabled = input.disabled || !input.value.trim();
	};

	watch([$connectionStatus, $activeChannel], () => {
		const status = $connectionStatus.get();
		const channel = $activeChannel.get();
		const off = status !== 'connected';
		input.disabled = off;
		input.placeholder =
			status === 'idle'
				? 'Disconnected for inactivity'
				: status === 'connecting'
					? 'Connecting…'
					: off
						? 'Not connected'
						: `Message ${channel}`;
		input.setAttribute('aria-label', `Message ${channel}`);
		syncSend();
		if (!off && document.activeElement === document.body) input.focus();
	});

	watch([$nick, $avatarUrl], () => {
		const nick = $nick.get();
		if (!nick && !$avatarUrl.get()) return;
		paintAvatar(
			avatar,
			nick,
			$avatarUrl.get(),
			nickColor(nick || '?'),
			nickInitial(nick || '?'),
		);
	});

	watch([$typing, $activeChannel], () => {
		const nicks = Object.keys($typing.get()[$activeChannel.get()] ?? {});
		if (!nicks.length) {
			if (typing.firstChild) typing.replaceChildren();
			return;
		}
		typing.replaceChildren(
			h(
				'span',
				{ className: 'kbve-chat__typing-dots', 'aria-hidden': 'true' },
				h('i'),
				h('i'),
				h('i'),
			),
			h('span', null, h('strong', null, typingText(nicks)), '…'),
		);
	});

	watch([$replyTarget, $activeChannel], () => {
		const r = activeReply();
		show(replying, !!r);
		if (!r) return;
		text(replyNick, r.nick);
		replyNick.style.color = nickColor(r.nick);
		text(replyText, snippet(r.content, 120));
		input.focus();
	});
	q(root, 'reply-close').addEventListener('click', clearReply);

	let typingChannel = $activeChannel.get();
	$activeChannel.listen((channel) => {
		if (channel !== typingChannel) notifyTyping(false);
		typingChannel = channel;
	});

	input.addEventListener('input', () => {
		syncSend();
		notifyTyping(!!input.value.trim() && !input.value.startsWith('/'));
	});

	input.addEventListener('keydown', (e) => {
		if (e.key === 'Escape' && activeReply()) {
			e.preventDefault();
			clearReply();
		}
	});

	$mention.listen((m) => {
		if (!m) return;
		const v = input.value;
		input.value = `${v}${v && !v.endsWith(' ') ? ' ' : ''}@${m.nick} `;
		syncSend();
		input.focus();
	});

	form.addEventListener('submit', (e) => {
		e.preventDefault();
		const trimmed = input.value.trim();
		if (!trimmed || input.disabled) return;

		if (trimmed.startsWith('/join ')) {
			const ch = trimmed.slice(6).trim();
			if (ch) joinChannel(ch.startsWith('#') ? ch : `#${ch}`);
		} else if (trimmed.startsWith('/part')) {
			const ch = trimmed.slice(5).trim();
			partChannel(ch || $activeChannel.get());
		} else if (trimmed.startsWith('/nick ')) {
			(window as any).kbve?.ws?.send(
				encoder.encode(`NICK ${trimmed.slice(6).trim()}\r\n`),
			);
		} else {
			void sendMessage(trimmed, activeReply()?.msgid);
			clearReply();
		}

		input.value = '';
		syncSend();
		input.focus();
	});
}
