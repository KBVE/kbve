import { renderProfileCard, type ProfileCardOptions } from "./card";
import { loadProfile } from "./data";

/**
 * The username in a profile href, relative (`/@name`) or absolute
 * (`https://kbve.com/@name/tab?x`); null for any other link or a name outside
 * `[A-Za-z0-9_-]`.
 */
export function parseUsernameFromHref(
  href: string | null | undefined,
): string | null {
  if (!href) return null;
  const marker = href.indexOf("/@");
  if (marker === -1) return null;
  const rest = href.slice(marker + 2);
  const raw = rest.split(/[/?#]/, 1)[0] ?? "";
  if (!/^[A-Za-z0-9_-]{1,64}$/.test(raw)) return null;
  return raw;
}

export interface ProfileHoverOptions extends ProfileCardOptions {
  nodeId?: string;
  /** Hover intent before showing (ms). */
  openDelay?: number;
  /** Grace before hiding (ms). */
  closeDelay?: number;
}

const DEFAULT_NODE_ID = "kbve-profile-hover";

/**
 * The compact profile card beside any `/@name` link on the page, on hover or
 * focus. One node serves every link through delegated listeners; a link with
 * `data-no-profile-hover` is left alone. Idempotent per document.
 */
export function initProfileHover(opts: ProfileHoverOptions = {}): void {
  if (typeof document === "undefined") return;

  const doc = document as Document & { __kbveProfileHover?: boolean };
  if (doc.__kbveProfileHover) return;
  doc.__kbveProfileHover = true;

  const nodeId = opts.nodeId ?? DEFAULT_NODE_ID;
  const openDelay = opts.openDelay ?? 150;
  const closeDelay = opts.closeDelay ?? 120;

  let node = document.getElementById(nodeId);
  if (!node) {
    node = document.createElement("div");
    node.id = nodeId;
    document.body.appendChild(node);
  }
  node.className = "kbve-profile-hover not-content";
  node.setAttribute("role", "tooltip");
  node.hidden = true;
  const tip = node;

  let openTimer: number | undefined;
  let closeTimer: number | undefined;
  let activeTrigger: HTMLElement | null = null;

  function position(trigger: HTMLElement) {
    const margin = 8;
    const r = trigger.getBoundingClientRect();
    tip.style.visibility = "hidden";
    tip.hidden = false;
    const tw = tip.offsetWidth;
    const th = tip.offsetHeight;

    let top = r.bottom + margin;
    if (top + th > window.innerHeight - margin && r.top - margin - th > 0) {
      top = r.top - margin - th;
    }
    let left = r.left;
    if (left + tw > window.innerWidth - margin) {
      left = window.innerWidth - margin - tw;
    }
    if (left < margin) left = margin;

    tip.style.top = `${Math.round(top)}px`;
    tip.style.left = `${Math.round(left)}px`;
    tip.style.visibility = "";
  }

  async function show(trigger: HTMLElement, username: string) {
    let profile;
    try {
      profile = await loadProfile(username);
    } catch {
      return;
    }
    if (activeTrigger !== trigger) return;
    tip.replaceChildren(
      renderProfileCard(
        {
          target: { name: username },
          profile,
          state: profile ? "found" : "missing",
          compact: true,
        },
        opts,
      ),
    );
    tip.dataset.open = "true";
    position(trigger);
  }

  function scheduleShow(trigger: HTMLElement, username: string) {
    window.clearTimeout(closeTimer);
    window.clearTimeout(openTimer);
    activeTrigger = trigger;
    openTimer = window.setTimeout(() => {
      void show(trigger, username);
    }, openDelay);
  }

  function hide() {
    window.clearTimeout(openTimer);
    activeTrigger = null;
    tip.hidden = true;
    delete tip.dataset.open;
  }

  function scheduleHide() {
    window.clearTimeout(openTimer);
    window.clearTimeout(closeTimer);
    closeTimer = window.setTimeout(hide, closeDelay);
  }

  function triggerFrom(
    target: EventTarget | null,
  ): { el: HTMLElement; username: string } | null {
    if (!(target instanceof Element)) return null;
    const anchor = target.closest<HTMLAnchorElement>("a[href]");
    if (!anchor || anchor.hasAttribute("data-no-profile-hover")) return null;
    const username = parseUsernameFromHref(anchor.getAttribute("href"));
    return username ? { el: anchor, username } : null;
  }

  document.addEventListener("mouseover", (e) => {
    const hit = triggerFrom(e.target);
    if (hit) scheduleShow(hit.el, hit.username);
  });

  document.addEventListener("mouseout", (e) => {
    const hit = triggerFrom(e.target);
    if (!hit) return;
    const related = e.relatedTarget;
    if (related instanceof Node && hit.el.contains(related)) return;
    scheduleHide();
  });

  document.addEventListener(
    "focusin",
    (e) => {
      const hit = triggerFrom(e.target);
      if (hit) scheduleShow(hit.el, hit.username);
    },
    true,
  );

  document.addEventListener(
    "focusout",
    (e) => {
      if (triggerFrom(e.target)) scheduleHide();
    },
    true,
  );

  window.addEventListener("scroll", hide, true);
  window.addEventListener("resize", hide);
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") hide();
  });
}
