import { useEffect, useRef } from 'react';
import '@kbve/astro/components/chat/chat.css';
import { chatRoomMarkup, mountChatRoom } from '@kbve/astro/components/chat';
import { registerDesktopChatHost } from '../lib/chatHost';
import { ViewTabs } from '../components/ViewTabs';
import { DiscordSettings } from '../components/settings/discord/DiscordSettings';
import { OnichanSettings } from './onichan';

interface Room {
	el: HTMLElement;
	hosts: Set<HTMLElement>;
}

const ROOM_KEY = '__kbveChatRoom';

/** One room per page, kept on window so a hot reload of this module reuses it. */
function chatRoom(): Room {
	const w = window as unknown as Record<string, Room | undefined>;
	const existing = w[ROOM_KEY];
	if (existing) return existing;
	registerDesktopChatHost();
	const holder = document.createElement('div');
	holder.innerHTML = chatRoomMarkup();
	const room: Room = {
		el: holder.firstElementChild as HTMLElement,
		hosts: new Set(),
	};
	// The app shows chat only when signed in, so the room opens as a member's while it connects.
	room.el.dataset.auth = 'auth';
	w[ROOM_KEY] = room;
	mountChatRoom(room.el);
	return room;
}

/** The view is rendered both in the page and in a card, so the room moves to whichever is shown. */
function place(room: Room): void {
	for (const host of room.hosts) {
		if (host.getClientRects().length === 0) continue;
		if (room.el.parentElement !== host) host.appendChild(room.el);
		return;
	}
}

function KbveChat() {
	const ref = useRef<HTMLDivElement>(null);
	useEffect(() => {
		const host = ref.current;
		if (!host) return;
		const room = chatRoom();
		room.hosts.add(host);
		const seen = new ResizeObserver(() => place(room));
		seen.observe(host);
		place(room);
		return () => {
			seen.disconnect();
			room.hosts.delete(host);
			if (room.el.parentElement === host) host.removeChild(room.el);
			place(room);
		};
	}, []);
	return <div ref={ref} className="desktop-chat" />;
}

export function ChatView() {
	return (
		<div className="view-column">
			<ViewTabs
				tabs={[
					{
						id: 'kbve',
						label: 'KBVE Chat',
						content: <KbveChat />,
					},
					{
						id: 'discord',
						label: 'Discord',
						content: <DiscordSettings />,
					},
					{
						id: 'mac',
						label: 'This Mac',
						content: <OnichanSettings />,
					},
				]}
			/>
		</div>
	);
}
