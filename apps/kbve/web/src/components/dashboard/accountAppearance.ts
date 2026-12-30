import {
	ProfileLinkKinds,
	type ProfileAppearance,
	type ProfileLinkKindValue,
} from '@kbve/proto/profile-schema';

export interface AppearanceDraft {
	photo: string;
	status: string;
	bio: string;
	accent: string;
	backdrop: string;
	links: Record<ProfileLinkKindValue, string>;
}

const PHOTO_ID = /^[0-9]{10,16}-[0-9a-f]{10,16}$/;

/** An Unsplash photo id, from the id itself or an images.unsplash.com URL. */
export function photoIdFrom(input: string): string | null {
	const s = input.trim();
	if (PHOTO_ID.test(s)) return s;
	const m =
		/^https:\/\/images\.unsplash\.com\/photo-([0-9]{10,16}-[0-9a-f]{10,16})(?:[?#].*)?$/.exec(
			s,
		);
	return m ? m[1] : null;
}

export function draftOf(a: Partial<ProfileAppearance>): AppearanceDraft {
	const links = Object.fromEntries(
		ProfileLinkKinds.map((k) => [k, '']),
	) as Record<ProfileLinkKindValue, string>;
	for (const l of a.links ?? []) links[l.kind] = l.handle;
	return {
		photo: a.banner_photo_id ?? '',
		status: a.status ?? '',
		bio: a.bio ?? '',
		accent: a.colors?.accent ?? '',
		backdrop: a.colors?.backdrop ?? '',
		links,
	};
}

/** What the page sends: a field left empty is left out, links in the sites' order. */
export function appearanceBody(d: AppearanceDraft): Partial<ProfileAppearance> {
	const text = (s: string) => (s.trim() ? s.trim() : undefined);
	const photo = d.photo.trim()
		? (photoIdFrom(d.photo) ?? d.photo.trim())
		: undefined;
	const colors = {
		...(d.accent ? { accent: d.accent } : {}),
		...(d.backdrop ? { backdrop: d.backdrop } : {}),
	};
	return {
		...(photo ? { banner_photo_id: photo } : {}),
		...(text(d.status) ? { status: text(d.status) } : {}),
		...(text(d.bio) ? { bio: text(d.bio) } : {}),
		...(Object.keys(colors).length ? { colors } : {}),
		links: ProfileLinkKinds.filter((k) => d.links[k].trim()).map((kind) => ({
			kind,
			handle: d.links[kind].trim(),
		})),
	};
}
