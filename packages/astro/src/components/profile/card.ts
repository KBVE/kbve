import type { ReadableAtom } from "nanostores";
import { h, show, watch, type Child } from "../../utils/dom";
import {
  $profiles,
  isProfileName,
  loadProfile,
  profileAvatar,
  profileKey,
  profileUrl,
  type Profile,
} from "./data";

/** Who a card is for. A `platform` other than irc is a bridged name with no KBVE profile to look up. */
export interface ProfileTarget {
  name: string;
  platform?: string;
}

export interface ProfileCardAction {
  label: string;
  href?: string;
  onClick?: () => void;
  primary?: boolean;
}

export interface ProfileCardOptions {
  isSelf?: (name: string) => boolean;
  /** The viewer's own avatar, for a self card whose profile has none. */
  selfAvatar?: () => string;
  color?: (name: string) => string;
  initial?: (name: string) => string;
  /** Beyond "View full profile", which the card adds for a known profile. */
  actions?: (name: string, isSelf: boolean) => ProfileCardAction[];
}

export type ProfileCardState = "loading" | "found" | "missing" | "error";

export interface ProfileCardView {
  target: ProfileTarget;
  profile: Profile | null;
  state: ProfileCardState;
  onRetry?: () => void;
  /** The hover form: avatar, names and linked accounts on one small card. */
  compact?: boolean;
}

const MAX_ROLES = 8;
const ACCENT = "var(--sl-color-accent, #6366f1)";

const defaultInitial = (name: string) =>
  name.trim().charAt(0).toUpperCase() || "?";

function rolesOf(profile: Profile): string[] {
  const names = profile.discord?.role_names ?? [];
  return Array.from(new Set(names)).filter(
    (r) => r !== "@everyone" && r !== "new role",
  );
}

function accountsOf(
  profile: Profile,
): { label: string; value: string; href?: string }[] {
  const chips = [];
  const { github, twitch, discord } = profile;
  if (github?.username)
    chips.push({
      label: "GitHub",
      value: github.username,
      href: `https://github.com/${encodeURIComponent(github.username)}`,
    });
  if (twitch?.username)
    chips.push({
      label: "Twitch",
      value: twitch.username,
      href: `https://twitch.tv/${encodeURIComponent(twitch.username)}`,
    });
  if (discord?.username)
    chips.push({ label: "Discord", value: discord.username });
  return chips;
}

const section = (label: string, ...body: Child[]) =>
  h(
    "div",
    { className: "kbve-profile-card__section" },
    h("div", { className: "kbve-profile-card__label" }, label),
    ...body,
  );

const chip = (label: string, value: string, href?: string) =>
  href
    ? h(
        "a",
        {
          href,
          target: "_blank",
          rel: "noopener noreferrer",
          className: "kbve-profile-card__chip",
        },
        h("b", null, label),
        ` ${value}`,
      )
    : h(
        "span",
        { className: "kbve-profile-card__chip" },
        h("b", null, label),
        ` ${value}`,
      );

const button = (a: ProfileCardAction) =>
  a.href
    ? h(
        "a",
        {
          href: a.href,
          className: `kbve-profile-card__btn${a.primary ? " kbve-profile-card__btn--primary" : ""}`,
        },
        a.label,
      )
    : h(
        "button",
        {
          type: "button",
          className: `kbve-profile-card__btn${a.primary ? " kbve-profile-card__btn--primary" : ""}`,
          onClick: a.onClick,
        },
        a.label,
      );

/** The card itself: banner, avatar, names, then what the profile holds. */
export function renderProfileCard(
  view: ProfileCardView,
  opts: ProfileCardOptions = {},
): HTMLElement {
  const { target, profile, state } = view;
  const name = target.name;
  const bridged = !!target.platform && target.platform !== "irc";
  const isSelf = opts.isSelf?.(name) ?? false;
  const color = opts.color?.(name) ?? ACCENT;
  const avatar =
    (profile && profileAvatar(profile)) ||
    (isSelf ? (opts.selfAvatar?.() ?? "") : "");
  const roles = profile ? rolesOf(profile) : [];
  const accounts = profile ? accountsOf(profile) : [];
  const character = profile?.rentearth?.active_character?.summary;

  const avatarEl = h(
    "span",
    { className: "kbve-profile-card__avatar-wrap" },
    avatar
      ? h("img", {
          src: avatar,
          alt: "",
          className: "kbve-profile-card__avatar",
        })
      : h(
          "span",
          {
            className:
              "kbve-profile-card__avatar kbve-profile-card__avatar--initial",
            style: { background: color },
          },
          (opts.initial ?? defaultInitial)(name),
        ),
    profile?.twitch?.is_live &&
      h("span", { className: "kbve-profile-card__live" }, "Live"),
  );
  const nickEl = h(
    "div",
    { className: "kbve-profile-card__nick", style: { color } },
    profile?.username ?? name,
    isSelf && h("span", { className: "kbve-profile-card__tag" }, "you"),
  );
  const handleEl = h(
    "div",
    { className: "kbve-profile-card__handle" },
    bridged ? `via ${target.platform}` : `@${name}`,
  );

  if (view.compact) {
    const chips = accounts.map((a) => chip(a.label, a.value));
    if (profile?.discord?.is_guild_member)
      chips.push(
        h(
          "span",
          {
            className: "kbve-profile-card__chip kbve-profile-card__chip--role",
          },
          "Member",
        ),
      );
    return h(
      "div",
      { className: "kbve-profile-card kbve-profile-card--compact" },
      h(
        "div",
        { className: "kbve-profile-card__head" },
        avatarEl,
        h("div", { className: "kbve-profile-card__names" }, nickEl, handleEl),
      ),
      chips.length > 0 &&
        h("div", { className: "kbve-profile-card__chips" }, ...chips),
    );
  }

  const body: Child[] = [avatarEl, nickEl, handleEl];

  if (state === "loading")
    body.push(
      h(
        "div",
        { className: "kbve-profile-card__section" },
        h("div", { className: "kbve-profile-card__shimmer" }),
        h("div", {
          className:
            "kbve-profile-card__shimmer kbve-profile-card__shimmer--short",
        }),
      ),
    );
  if (state === "missing")
    body.push(
      h(
        "p",
        { className: "kbve-profile-card__note" },
        bridged
          ? `Chatting from ${target.platform} — no KBVE profile linked.`
          : "No KBVE profile under this name yet.",
      ),
    );
  if (state === "error")
    body.push(
      h(
        "p",
        { className: "kbve-profile-card__note" },
        "Couldn't load this profile. ",
        view.onRetry &&
          h(
            "button",
            {
              type: "button",
              className: "kbve-profile-card__retry",
              onClick: view.onRetry,
            },
            "Try again",
          ),
      ),
    );
  if (character?.display_name)
    body.push(
      section(
        "RentEarth",
        h(
          "div",
          { className: "kbve-profile-card__character" },
          character.display_name,
          typeof character.level === "number" &&
            h(
              "span",
              { className: "kbve-profile-card__level" },
              `Lv ${character.level}`,
            ),
        ),
      ),
    );
  if (accounts.length)
    body.push(
      section(
        "Linked",
        h(
          "div",
          { className: "kbve-profile-card__chips" },
          ...accounts.map((a) => chip(a.label, a.value, a.href)),
        ),
      ),
    );
  if (roles.length) {
    const role = (t: string) =>
      h(
        "span",
        {
          className: "kbve-profile-card__chip kbve-profile-card__chip--role",
        },
        t,
      );
    body.push(
      section(
        "Roles",
        h(
          "div",
          { className: "kbve-profile-card__chips" },
          ...roles.slice(0, MAX_ROLES).map(role),
          roles.length > MAX_ROLES && role(`+${roles.length - MAX_ROLES}`),
        ),
      ),
    );
  }

  const actions: ProfileCardAction[] = [
    ...(profile
      ? [
          {
            label: "View full profile →",
            href: profileUrl(profile.username),
            primary: true,
          },
        ]
      : []),
    ...(opts.actions?.(name, isSelf) ?? []),
  ];
  if (actions.length)
    body.push(
      h(
        "div",
        { className: "kbve-profile-card__actions" },
        ...actions.map(button),
      ),
    );

  return h(
    "div",
    { className: "kbve-profile-card" },
    h("div", {
      className: "kbve-profile-card__banner",
      style: { color },
    }),
    h("div", { className: "kbve-profile-card__body" }, ...body),
  );
}

/**
 * The card as a dialog over the page, open while `$open` holds a target.
 * Looks the profile up as it opens and repaints as the answer lands.
 */
export function mountProfileCard(
  host: HTMLElement,
  $open: ReadableAtom<ProfileTarget | null>,
  close: () => void,
  opts: ProfileCardOptions & { deps?: ReadableAtom<unknown>[] } = {},
): () => void {
  let failed = false;
  let loadedFor = "";
  let painted = "";

  const request = (name: string) => {
    failed = false;
    loadProfile(name).catch(() => {
      if ($open.get()?.name !== name) return;
      failed = true;
      paint();
    });
  };

  const paint = () => {
    const target = $open.get();
    show(host, !!target);
    if (!target) {
      host.replaceChildren();
      loadedFor = "";
      painted = "";
      return;
    }

    const name = target.name;
    const bridged = !!target.platform && target.platform !== "irc";
    const lookup = !bridged && isProfileName(name);
    if (lookup && loadedFor !== name) {
      loadedFor = name;
      request(name);
    }

    const known = lookup ? $profiles.get()[profileKey(name)] : null;
    const state: ProfileCardState =
      known === undefined
        ? failed
          ? "error"
          : "loading"
        : known
          ? "found"
          : "missing";

    // state, not just known: JSON writes undefined (loading) and null
    // (no such profile) alike, which left a missing name on the shimmer.
    const signature = JSON.stringify([
      target,
      state,
      known,
      opts.isSelf?.(name),
      opts.selfAvatar?.(),
    ]);
    if (signature === painted) return;
    painted = signature;

    const card = renderProfileCard(
      {
        target,
        profile: known ?? null,
        state,
        onRetry: () => request(name),
      },
      opts,
    );
    card.addEventListener("click", (e) => e.stopPropagation());
    card.prepend(
      h(
        "button",
        {
          type: "button",
          className: "kbve-profile-card__close",
          "aria-label": "Close",
          onClick: close,
        },
        "×",
      ),
    );

    host.replaceChildren(
      h(
        "div",
        {
          className: "kbve-profile-card__backdrop",
          role: "dialog",
          "aria-modal": "true",
          "aria-label": `${name}'s profile`,
          onClick: close,
        },
        card,
      ),
    );
  };

  const stop = watch([$open, $profiles, ...(opts.deps ?? [])], paint);
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape" && $open.get()) close();
  };
  document.addEventListener("keydown", onKey);
  return () => {
    stop();
    document.removeEventListener("keydown", onKey);
  };
}
