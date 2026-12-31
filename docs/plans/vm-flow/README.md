---
audited: 2026-12-10
status: partial
issues: [55, 322, 324, 325, 326, 327, 328, 329]
---

# vm-flow: from sign-in to a machine's screen

Tracked in [#329](https://gitlab.com/kbve/workspace/-/work_items/329). Two
kinds of machine: KubeVirt VMs on `/dashboard/vm/`, and the gmktec, one Windows
desktop that staff share over Vibeshine.

## Where things stand

- **Sharing the gmktec** landed in f2069ac3df (kbve-web 1.0.441). A viewer
  joins the running stream at its settings; `openSession` in
  `apps/kbve/web/src/components/dashboard/vibeshineService.ts` deletes nobody's
  session. Not yet tried by two people on the real host.
- **The host shares one capture.** Every viewer gets the same app, resolution,
  fps, bitrate and codec, and the encoder follows the slowest connection.
- **No web code opens a KubeVirt VM's screen**, though
  `services/desktop-proxy` serves VNC.
- **Console tickets are minted and never spent**: `Tickets::consume` in
  `services/desktop-proxy/src/ticket.rs` has no caller outside tests.

## Fixed constraints

- Media is direct. No TURN or other relay, and no player traffic over
  WireGuard (#322).
- Argo syncs `kube/` from `main`, so a manifest merge is a deploy.

## Work, in order

| # | Work | Where | Check |
| --- | --- | --- | --- |
| 1 | Two people stay connected (#324) | live | Both play 2 minutes; one leaves and rejoins; neither drops |
| 2 | Streams belong to whoever opened them (#328) | !1004 | Another user's DELETE, offer and ICE get 403 |
| 3 | Consoles take one-use tickets (#55) | `wt/vm-console-tickets`, on !1004 | Replayed, expired and wrong-path tickets are refused |
| 4 | Abandoned sessions end (#325) | `wt/vm-ghost-sessions`, on !1004 | No offer: gone. Connecting or live: untouched |
| 5 | Joiners watch first | !1002 | Joining moves no cursor |
| 6 | The VM page asks before stopping | !1003 | Signed-in start, stop and failure on a real VM |
| 7 | windows-builder's screen (#326) | `wt/vm-console-viewer`, on !1003 | Open, control, reconnect and close on the real VM |
| 8 | The web stops sending `?access_token=` (#55) | after 3 and 7 | No session token in any console URL |
| 9 | Idle shutdown and boot jobs (#327) | !1006 | VNC probe works in virt-launcher; an idle VM still stops |

Steps 2 and 5 are independent and can land in either order. Step 9 waits until
the cluster can be watched.

## Open questions for the owner

1. Is noVNC (`@novnc/novnc`, MPL-2.0) an acceptable dependency? (#326)
2. May View-only staff control a VM, only watch it, or neither? (#328)
3. May the gmktec's display-off and sleep timers be lengthened, if players
   come back to a lock screen? (#324)
