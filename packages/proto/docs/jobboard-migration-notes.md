# `jobboard` migration notes

Captured 2026-09-15 from `kbve/kbve` @ `packages/data/proto/jobboard/jobboard.proto`
(330 lines).

**Status: landed as `kbve/jobboard/v1/`. The Zod half moved with it.
`apps/jobboard` still builds its Rust from the frozen tree.**

---

## 1. The enums existed and the fields did not use them

`GigStatus`, `ApplicationStatus` and `EngagementStatus` were declared in the
frozen file and referenced by **nothing**. `Gig.status`, `Application.status`
and `Engagement.status` were all `int32`.

The SQL is more committed to these enums than the proto was. Its column
comments name them outright:

```sql
comment on column jobboard.gigs.status is
  'GigStatus: 0=draft, 1=pending_review, 2=open, 4=filled, 8=closed, 16=expired';
comment on column jobboard.applications.status is
  'ApplicationStatus: 0=submitted, ...';
comment on column jobboard.engagements.status is
  'EngagementStatus: 0=active, 1=completed, 2=cancelled';
```

So the database points at a schema that declined to point back. All three are
their enum now.

## 2. Nine more value sets lived only in a SQL comment

None of these had an enum at all:

| column | values |
|---|---|
| `verticals.status` | inactive, active, featured |
| `taxonomy.kind` | discipline, tool, skill |
| `taxonomy.status` | inactive, active, deprecated |
| `talent_profiles.availability` | open, limited, closed |
| `member_applications.status` | pending, approved, rejected |
| `gigs.location_pref` | remote, onsite, hybrid |
| `notifications.kind` | system, application, accepted, message, review, admin |
| `MediaAttachment.media_type` | (undocumented anywhere) |
| `ProfileLink.kind` | github, linkedin, website, x, itch, artstation, other |

The last two are the odd pair. `media_type` was an `int32` with no documented
set in the proto, the SQL or the TypeScript -- the column is JSONB checked only
for being an array -- so `MediaType` here is the schema's own claim rather than
a transcription. `ProfileLink.kind` was a `string` whose seven values were a
trailing comment, and the Zod config had already written them out as a
`z.enum`; the generated enum emits the identical seven.

## 3. Zero is a real value in nine of them

`jobboard`'s columns are `integer` with `CHECK` constraints, and the zero of
nine of these sets is a state a row is actually in -- a draft gig, a submitted
application, an active engagement, an open report, a remote gig, a pending
membership, an inactive vertical, an open availability, a system notification.
Most are also the column `DEFAULT`.

The enums are numbered as the columns number them, and `buf.yaml` carries the
`ENUM_ZERO_VALUE_SUFFIX` ignore for this file alongside `mc_lot` and the GitHub
event queue, under the reason those already share.

`TaxonomyKind`, `ReportTarget` and `BudgetType` keep an `UNSPECIFIED` zero,
because theirs genuinely is one: the first two are constrained to start at 1,
and `budget_type = 0` means the poster did not say.

## 4. Two enums are numbered as bitmasks and used as single values

`GigStatus` is 0, 1, 2, 4, 8, 16 and `notifications.kind` likewise -- the
latter's column comment even opens with "single value:". The numbers are in the
tables and in partial indexes (`where status = 2`), so they stay, and each is
documented as what it is rather than quietly renumbered.

`Capability` is a real bitmask: `requested_capabilities` and
`grant_capabilities` are masks, and an application can ask to both post and
take.

## 5. Identifiers

The record messages carried `bytes id`, and the membership envelope carried
`string id`, with a comment explaining why:

> Membership API envelope: string ids so one message serves REST JSON + gRPC.

The record half is `kbve.type.v1.Ulid` now, which says what those bytes are.
The envelope stays textual: it crosses a JSON boundary, and that was already
the deliberate half.

Nothing decodes the record messages today -- see §6 -- so this costs nothing.

## 6. `JobBoardRpc` did not come across

The frozen file declared two services. `MembershipService` is implemented in
`apps/jobboard/src/grpc.rs`. `JobBoardRpc` -- fourteen RPCs covering gigs,
applications, engagements, reviews and messages -- is implemented by nothing
and called by nothing.

It is also the exact shape buf's RPC naming rule exists to prevent:

```protobuf
rpc CreateGig (Gig) returns (Ack);
rpc ApplyToGig (Application) returns (Ack);
```

The request is the stored record, so `CreateGig` cannot gain a field without
changing the row every other caller reads, and every RPC shares one `Ack`.
Carrying it across meant either inventing twenty-eight wrapper messages for
calls nobody makes, or ignoring the lint rule for a service with no
implementation. It is not in `kbve/jobboard/v1/`, and writing it means writing
the wrappers.

`MembershipService` got its wrappers: `SubmitApplicationInput` and
`GetMembershipRequest` became `SubmitMembershipRequest` /
`SubmitMembershipResponse` and `GetMyMembershipRequest` /
`GetMyMembershipResponse`, and `Ack` became `kbve.common.v1.Result`.

## 7. What the flip cost on the TypeScript side

`Capability` is imported as a value and indexed by its proto value names, which
`ENUM_VALUE_PREFIX` renames: `CAP_TAKER` is `CAPABILITY_TAKER`. Four call sites
in `apps/jobboard/web` -- two in `VettingView.tsx`, two in `apply.tsx` -- were
updated. `tsc` found them; nothing else in the workspace indexes those names
except the codegen's own test fixtures, which build their descriptors by hand.

Every other export name is held by `schemaNames` and `typeNames`:
`MembershipApplicationSchema`, `AdminApplicationSchema`,
`SubmitApplicationInputSchema` and the numeric enum objects keep their
spellings, so `types.ts` and `client.ts` are untouched. All twenty-two names
they import still resolve.

Two fields tightened: `ProfileLink.kind` moved from a hand-written `z.enum` in
the config to the generated one (identical values), and the two application
views' `status` moved from `z.number()` to the `MembershipStatus` literal
union.

## 8. Recorded, not done

1. **`apps/jobboard/build.rs` still compiles the frozen proto.** Repointing it
   at `kbve.jobboard.v1` rewrites `src/proto/jobboard.rs` and `src/grpc.rs`,
   and it is the same follow-up `apps/rows` has.
2. **`apps/jobboard/web/src/api/types.ts` hand-declares the domain types** --
   `Vertical`, `Gig` and the rest -- as TypeScript interfaces, with a header
   saying they "mirror the JSON the Rust/Axum API will eventually return". They
   are the same records this file describes. Generating them is the change that
   stops the two drifting, and it is larger than this PR.
3. **`Notification.payload` and `AuditLog.detail` are `bytes`** holding JSON.
   `google.protobuf.Struct` is the honest type, as it is for
   `kbve.discordsh.v1.Profile.skills`, but every kind carries a different shape
   and nothing decodes them today.
4. **`TalentProfile.currency` and `Gig.currency` are ISO 4217 strings** rather
   than `kbve.wallet.v1.CurrencyKind`. That enum counts KBVE's own balances;
   these are what a client pays in. Left as it is, deliberately.
