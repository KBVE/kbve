import { atom } from 'nanostores';
import type { ChatMessage } from './store';

export interface ReplyTarget {
	channel: string;
	msgid: string;
	nick: string;
	content: string;
}

export const $replyTarget = atom<ReplyTarget | null>(null);

export function replyTo(msg: ChatMessage): void {
	if (!msg.msgid) return;
	$replyTarget.set({
		channel: msg.channel,
		msgid: msg.msgid,
		nick: msg.nick,
		content: msg.content,
	});
}

export function clearReply(): void {
	$replyTarget.set(null);
}

export function snippet(text: string, max = 90): string {
	const flat = text.replace(/\s+/g, ' ').trim();
	return flat.length > max ? `${flat.slice(0, max - 1)}…` : flat;
}
