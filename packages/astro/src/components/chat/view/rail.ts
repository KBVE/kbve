import { $authState, $avatarUrl } from '../auth';
import {
	$activeChannel,
	$channelList,
	$connectionStatus,
	$nick,
	joinChannel,
	partChannel,
	switchChannel,
	type ChannelState,
} from '../service';
import { nickColor, nickInitial } from '../lib/format';
import { openProfile } from '../lib/profile';
import { h, keyed, paintAvatar, q, show, text, watch } from '../lib/dom';

const PROTECTED_CHANNELS = new Set(['#general']);

const ME_STATUS: Record<string, string> = {
	connected: 'Online',
	connecting: 'Connecting…',
	idle: 'Away — idle',
	error: 'Offline',
	disconnected: 'Offline',
};

function channelRow(ch: ChannelState): HTMLElement {
	const bare = ch.name.replace(/^#/, '');
	const row = h(
		'div',
		{ className: 'kbve-chat__channel-row' },
		h(
			'button',
			{
				type: 'button',
				className: 'kbve-chat__channel-item',
				'data-channel': ch.name,
			},
			h(
				'span',
				{ className: 'kbve-chat__channel-item-hash', 'aria-hidden': 'true' },
				'#',
			),
			h('span', { className: 'kbve-chat__channel-item-name' }, bare),
		),
	);
	if (!PROTECTED_CHANNELS.has(ch.name.toLowerCase())) {
		row.append(
			h(
				'button',
				{
					type: 'button',
					className: 'kbve-chat__channel-leave',
					'data-leave': ch.name,
					title: `Leave ${ch.name}`,
					'aria-label': `Leave ${ch.name}`,
				},
				'×',
			),
		);
	}
	return row;
}

function paintRow(row: HTMLElement, ch: ChannelState, active: string): void {
	const on = ch.name === active;
	row.classList.toggle('kbve-chat__channel-row--active', on);
	const item = row.querySelector<HTMLElement>('.kbve-chat__channel-item')!;
	item.classList.toggle('kbve-chat__channel-item--active', on);
	let badge = item.querySelector<HTMLElement>('.kbve-chat__channel-badge');
	if (ch.unread > 0) {
		badge ??= item.appendChild(
			h('span', { className: 'kbve-chat__channel-badge' }),
		);
		text(badge, ch.unread > 99 ? '99+' : String(ch.unread));
	} else badge?.remove();
}

export function mountRail(root: HTMLElement): void {
	const list = q(root, 'channels');
	const joinToggle = q(root, 'join-toggle');
	const joinForm = q<HTMLFormElement>(root, 'join-form');
	const joinInput = q<HTMLInputElement>(root, 'join-input');

	// Before the socket has joined anything the room still shows the default
	// channel's history, so the rail names it rather than nothing.
	watch([$channelList, $activeChannel], () => {
		const active = $activeChannel.get();
		const joined = $channelList.get();
		const channels = joined.length
			? joined
			: [{ name: active, topic: '', users: [], unread: 0 }];
		keyed(
			list,
			channels,
			(c) => c.name,
			channelRow,
			(row, c) => paintRow(row, c, active),
		);
	});

	list.addEventListener('click', (e) => {
		const target = e.target as HTMLElement;
		const leave = target.closest<HTMLElement>('[data-leave]');
		if (leave?.dataset.leave) {
			e.stopPropagation();
			if (window.confirm(`Leave ${leave.dataset.leave}?`))
				partChannel(leave.dataset.leave);
			return;
		}
		const item = target.closest<HTMLElement>('[data-channel]');
		if (item?.dataset.channel) switchChannel(item.dataset.channel);
	});

	joinToggle.addEventListener('click', () => {
		const opening = joinForm.hidden !== false;
		joinForm.hidden = !opening;
		joinToggle.classList.toggle('kbve-chat__icon-btn--active', opening);
		if (opening) joinInput.focus();
	});

	joinForm.addEventListener('submit', (e) => {
		e.preventDefault();
		const value = joinInput.value.trim();
		if (!value) return;
		joinChannel(value.startsWith('#') ? value : `#${value}`);
		joinInput.value = '';
		joinForm.hidden = true;
		joinToggle.classList.remove('kbve-chat__icon-btn--active');
	});

	const me = q(root, 'me');
	const meAvatar = q(root, 'me-panel-avatar');
	const presence = q(root, 'me-presence');
	const meNick = q(root, 'me-nick');
	const meStatus = q(root, 'me-status');

	watch([$authState, $avatarUrl, $nick, $connectionStatus], () => {
		const nick = $nick.get() || meNick.textContent || '';
		const status = $connectionStatus.get();
		show(me, !!nick);
		if (!nick) return;
		text(meNick, nick);
		text(meStatus, ME_STATUS[status] ?? status);
		presence.className = `kbve-chat__user-presence kbve-chat__user-presence--${status}`;
		paintAvatar(
			meAvatar,
			nick,
			$avatarUrl.get(),
			nickColor(nick),
			nickInitial(nick),
		);
	});

	me.addEventListener('click', () => {
		const nick = $nick.get() || meNick.textContent;
		if (nick) openProfile(nick);
	});
}
