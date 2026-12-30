import { $avatarUrl, $bootError, $swReady } from '../auth';
import {
	$activeChannel,
	$activeUsers,
	$channels,
	$connectionStatus,
	$error,
	$nick,
	disconnect,
	reconnect,
	type ConnectionStatus,
} from '../service';
import { nickColor, nickInitial } from '../lib/format';
import { paintAvatar, q, show, text, watch } from '../lib/dom';

const STATUS_LABEL: Record<ConnectionStatus, string> = {
	connected: 'Online',
	connecting: 'Connecting…',
	disconnected: 'Offline',
	idle: 'Idle',
	error: 'Error',
};

export function mountHeader(root: HTMLElement, wsUrl: string): void {
	const name = q(root, 'channel-name');
	const topic = q(root, 'channel-topic');
	const count = q(root, 'channel-count');

	watch([$activeChannel, $channels, $activeUsers], () => {
		const channel = $activeChannel.get();
		text(name, channel.replace(/^#/, ''));
		const t = $channels.get().get(channel)?.topic ?? '';
		text(topic, t);
		topic.title = t;
		show(topic, !!t);
		const n = $activeUsers.get().length;
		text(count, n ? `${n} ${n === 1 ? 'member' : 'members'}` : '');
	});

	const status = q(root, 'status');
	const dot = q(root, 'status-dot');
	const label = q(root, 'status-label');
	const btn = q<HTMLButtonElement>(root, 'status-btn');

	watch([$connectionStatus, $error, $swReady, $bootError], () => {
		const s = $connectionStatus.get();
		const failed = !!$bootError.get();
		const ready = $swReady.get() || failed;
		dot.className = `kbve-chat__status-dot kbve-chat__status-dot--${ready ? s : 'connecting'}`;
		text(label, ready ? STATUS_LABEL[s] : 'Connecting…');
		status.title = !ready
			? 'Waiting for chat worker…'
			: $error.get() || STATUS_LABEL[s];
		text(
			btn,
			s === 'connected'
				? 'Disconnect'
				: s === 'idle' || s === 'error'
					? 'Reconnect'
					: 'Connect',
		);
		btn.classList.toggle('kbve-chat__btn--danger', s === 'connected');
		btn.disabled =
			(!$swReady.get() && s !== 'connected') || s === 'connecting';
	});

	btn.addEventListener('click', () => {
		if ($connectionStatus.get() === 'connected') void disconnect();
		else if ($swReady.get()) void reconnect(wsUrl);
	});

	const me = q(root, 'me-avatar');
	watch([$avatarUrl, $nick], () => {
		const nick = $nick.get();
		if (!nick && !$avatarUrl.get()) return;
		paintAvatar(
			me,
			nick,
			$avatarUrl.get(),
			nickColor(nick || '?'),
			nickInitial(nick || '?'),
		);
		me.title = nick;
	});
}
