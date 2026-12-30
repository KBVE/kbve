# @kbve/dash

The data behind kbve.com's dashboard, shared with KBVE Desktop so the two stay
one to one.

Every shape is a kbve proto: `schemas/proto/kbve/platform/v1` defines it,
`dashboard-proxy` builds it from the generated Rust (`tools/dashboard-feeds`
writes `kbve.feeds.v1` as proto3 JSON), and this package parses it
with the generated schema from `@kbve/proto`. Nothing here declares a wire type
by hand. What lives here is the reading of that data both surfaces share:
status names, health rules, formatters, and each card's figures, labels and
tones (`cards.ts`), with no HTML or colours: each app draws those itself.

`get` is the caller's: kbve.com passes a fetch against its dashboard proxy with
the visitor's Supabase token; the desktop passes one through its Rust backend
with the signed-in session. Paths are `/dashboard/...`, except the telemetry
reads', whose `MetricsGet` asks the metrics service for `/api/v1/...`, and the
weekly feeds' (`feeds.ts`), public files at `/data/dashboard/...` that are asked
for without a token.

`@kbve/dash/react` holds the components both apps draw. They read `get` and
their state from the `DashProvider` above them, and take their colours from
`@kbve/ui` tokens; import `@kbve/dash/react/alerts.css` or `rows-telemetry.css`
beside them.

A source that did not answer is never a zero or an all-clear: a read answers
null or throws, and the card shows a dash or Unavailable. A partial read says how
much was read (`CardView.partial`, or a `200+`), and a true zero stays zero.
