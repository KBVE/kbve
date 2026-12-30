import type { MailboxStats } from '../../lib/api';

export function profileFields(s: MailboxStats): Record<string, string> {
	return {
		address: s.address ?? '',
		inbound: String(s.inbound),
		outbound: String(s.outbound),
		retention: String(s.retention_days),
		'retention-rule': String(s.retention_days),
	};
}

/// Self-contained: the profile page inlines this to paint cached values early.
export function readProfileCache(): MailboxStats | null {
	try {
		return JSON.parse(localStorage.getItem('hm-profile') || 'null');
	} catch {
		return null;
	}
}

export function writeProfileCache(s: MailboxStats | null) {
	try {
		if (s) localStorage.setItem('hm-profile', JSON.stringify(s));
		else localStorage.removeItem('hm-profile');
	} catch {
		// storage blocked; the next visit paints the skeleton instead
	}
}
