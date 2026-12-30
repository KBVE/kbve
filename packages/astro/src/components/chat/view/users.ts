import { $avatarUrl } from '../auth';
import {
	$activeChannel,
	$activeUsers,
	$away,
	$channels,
	$connectionStatus,
	$nick,
	$typing,
} from '../service';
import { nickColor, nickInitial } from '../lib/format';
import {
	$profiles,
	openProfile,
	prefetchProfiles,
	profileAvatar,
	profileKey,
} from '../lib/profile';
import { h, keyed, paintAvatar, q, text, watch } from '../lib/dom';

type Row =
	| { kind: 'empty'; key: string; text: string }
	| { kind: 'label'; key: string; text: string }
	| { kind: 'user'; key: string; nick: string; op: boolean; away: boolean };

function dots(): HTMLElement {
	return h(
		'span',
		{
			className: 'kbve-chat__typing-dots kbve-chat__typing-dots--inline',
			title: 'Typing',
			'aria-label': 'typing',
		},
		h('i'),
		h('i'),
		h('i'),
	);
}

function create(row: Row): HTMLElement {
	if (row.kind === 'empty')
		return h('div', { className: 'kbve-chat__empty-note' });
	if (row.kind === 'label')
		return h('div', { className: 'kbve-chat__users-section-label' });
	return h(
		'button',
		{
			type: 'button',
			className: 'kbve-chat__user-item kbve-chat__user-item--btn',
			'data-nick': row.nick,
			title: `Open ${row.nick}'s profile`,
		},
		h(
			'span',
			{ className: 'kbve-chat__user-avatar-wrap' },
			h('span', { className: 'kbve-chat__user-avatar' }),
			h('span', { className: 'kbve-chat__user-presence' }),
		),
		h('span', { className: 'kbve-chat__user-name' }, row.nick),
	);
}

export function mountUsers(root: HTMLElement): void {
	const label = q(root, 'users-label');
	const list = q(root, 'users');

	let prefetched = '';
	watch(
		[
			$activeUsers,
			$activeChannel,
			$away,
			$channels,
			$typing,
			$nick,
			$avatarUrl,
			$profiles,
			$connectionStatus,
		],
		() => {
			const users = $activeUsers.get();
			const channel = $activeChannel.get();
			const ops = new Set($channels.get().get(channel)?.ops ?? []);
			const typing = $typing.get()[channel] ?? {};
			const self = $nick.get();
			const profiles = $profiles.get();
			const away = $away.get();

			const key = users.join('\n');
			if (key !== prefetched) {
				prefetched = key;
				prefetchProfiles(users);
			}

			const here = users.filter((u) => !away.has(u));
			text(label, here.length ? `Online — ${here.length}` : 'Online');

			const byName = (a: string, b: string) =>
				a.localeCompare(b, undefined, { sensitivity: 'base' });
			const mods = here.filter((u) => ops.has(u)).sort(byName);
			const members = here.filter((u) => !ops.has(u)).sort(byName);
			const gone = users.filter((u) => away.has(u)).sort(byName);
			const rows: Row[] = [];
			if (users.length === 0) {
				rows.push({
					kind: 'empty',
					key: 'empty',
					text:
						$connectionStatus.get() === 'connected'
							? 'No one here yet'
							: 'Members show once you are connected.',
				});
			}
			const sections = [
				{ name: 'Moderators', users: mods, away: false },
				{ name: 'Members', users: members, away: false },
				{ name: 'Away', users: gone, away: true },
			].filter((s) => s.users.length);
			for (const s of sections) {
				if (sections.length > 1) {
					rows.push({
						kind: 'label',
						key: `label:${s.name}`,
						text: `${s.name} — ${s.users.length}`,
					});
				}
				for (const nick of s.users)
					rows.push({
						kind: 'user',
						key: `user:${nick}`,
						nick,
						op: ops.has(nick),
						away: s.away,
					});
			}

			keyed(
				list,
				rows,
				(r) => r.key,
				create,
				(node, r) => {
					if (r.kind !== 'user') {
						text(node, r.text);
						return;
					}
					node.classList.toggle('kbve-chat__user-item--away', r.away);
					node.title = r.away
						? `${r.nick} is away. Open their profile`
						: `Open ${r.nick}'s profile`;
					const known = profiles[profileKey(r.nick)];
					const avatar =
						(known && profileAvatar(known)) ||
						(r.nick === self ? $avatarUrl.get() : '');
					paintAvatar(
						node.querySelector('.kbve-chat__user-avatar')!,
						r.nick,
						avatar,
						nickColor(r.nick),
						nickInitial(r.nick),
					);
					const tail: HTMLElement[] = [];
					if (typing[r.nick])
						tail.push(node.querySelector('.kbve-chat__typing-dots') ?? dots());
					if (r.op)
						tail.push(
							node.querySelector('.kbve-chat__user-op') ??
								h(
									'span',
									{
										className: 'kbve-chat__user-op',
										title: 'Channel moderator',
									},
									'mod',
								),
						);
					if (r.nick === self)
						tail.push(
							node.querySelector('.kbve-chat__user-you-tag') ??
								h('span', { className: 'kbve-chat__user-you-tag' }, 'you'),
						);
					const name = node.querySelector('.kbve-chat__user-name')!;
					while (name.nextSibling) name.nextSibling.remove();
					node.append(...tail);
				},
			);
		},
	);

	list.addEventListener('click', (e) => {
		const hit = (e.target as HTMLElement).closest<HTMLElement>('[data-nick]');
		if (hit?.dataset.nick) openProfile(hit.dataset.nick);
	});
}
