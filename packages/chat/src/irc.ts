import { ChatKind } from './generated/chat-schema';
import { parseEnvelope, platformToWire, wireTagForKind } from './codec.js';

export interface ParsedIrcMessage {
	nick: string;
	command: string;
	params: string[];
	trailing?: string;
	tags?: Record<string, string>;
}

const TAG_ESCAPES: Record<string, string> = {
	':': ';',
	s: ' ',
	'\\': '\\',
	r: '\r',
	n: '\n',
};

function parseTags(raw: string): Record<string, string> {
	const tags: Record<string, string> = {};
	for (const pair of raw.split(';')) {
		if (!pair) continue;
		const eq = pair.indexOf('=');
		const key = eq === -1 ? pair : pair.slice(0, eq);
		const value = eq === -1 ? '' : pair.slice(eq + 1);
		tags[key] = value.replace(/\\(.?)/g, (_, c: string) => TAG_ESCAPES[c] ?? c);
	}
	return tags;
}

export function parseIrcLine(line: string): ParsedIrcMessage | null {
	let nick = '';
	let rest = line;
	let tags: Record<string, string> | undefined;

	if (rest.startsWith('@')) {
		const spaceIdx = rest.indexOf(' ');
		if (spaceIdx === -1) return null;
		tags = parseTags(rest.slice(1, spaceIdx));
		rest = rest.slice(spaceIdx + 1).trimStart();
	}

	if (rest.startsWith(':')) {
		const spaceIdx = rest.indexOf(' ');
		if (spaceIdx === -1) return null;
		nick = rest.slice(1, spaceIdx).split('!')[0];
		rest = rest.slice(spaceIdx + 1);
	}

	let trailing: string | undefined;
	const trailIdx = rest.indexOf(' :');
	if (trailIdx !== -1) {
		trailing = rest.slice(trailIdx + 2);
		rest = rest.slice(0, trailIdx);
	}

	const parts = rest.split(' ').filter(Boolean);
	if (parts.length === 0) return null;

	return {
		nick,
		command: parts[0].toUpperCase(),
		params: parts.slice(1),
		trailing,
		...(tags ? { tags } : {}),
	};
}

export type DecodedMessageType = 'message' | 'notice' | 'event' | 'system';

export interface DecodedMessage {
	sender: string;
	content: string;
	type: DecodedMessageType;
	platform?: string;
	eventTag?: string;
	payload?: Record<string, unknown>;
}

export function decodeIrcTrailing(
	command: string,
	trailing: string,
	fallbackNick: string,
	channel: string,
): DecodedMessage {
	const env = parseEnvelope(trailing, { channel });
	if (!env) {
		return {
			sender: fallbackNick,
			content: trailing,
			type: command === 'NOTICE' ? 'notice' : 'message',
		};
	}

	const tag = wireTagForKind(env.kind, env.custom_kind);
	const isEvent = tag.startsWith('EVENT:');
	let type: DecodedMessageType;
	if (isEvent) type = 'event';
	else if (env.kind === ChatKind.CHAT_KIND_NOTICE) type = 'notice';
	else if (env.kind === ChatKind.CHAT_KIND_SYSTEM) type = 'system';
	else type = 'message';

	return {
		sender: env.sender || fallbackNick,
		content: env.content,
		type,
		platform: platformToWire(env.platform),
		...(isEvent ? { eventTag: tag } : {}),
		...(env.payload ? { payload: env.payload } : {}),
	};
}
