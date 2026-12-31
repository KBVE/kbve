# KBVESupabase

Supabase integration for Unreal Engine 5. GoTrue auth (email/password, OAuth, magic-link OTP), JWT storage with auto-refresh, PostgREST helpers, and account management. Drop-in account layer for KBVE games.

## Features

- **Auth** — email + password sign-in/sign-up, anonymous sign-in, magic-link OTP (email + SMS phone), password recovery, full OAuth (Google/GitHub/Discord/Twitch/Apple/Azure) via PKCE + RFC 8252 loopback.
- **Session management** — refresh-token timer (`RefreshLeadSeconds` before expiry), persistent, encrypted disk session per-project at `<ProjectSaved>/KBVESupabase/<slug>.session.json`, automatic refresh + retry on HTTP 401 for managed calls.
- **JWT** — client-side claims decode (no signature verification — server-side responsibility); `kbve_username` hoisted out of `user_metadata` / `app_metadata` to match the GoTrue Custom Access Token hook used by `kbve.com`.
- **Storage** — `UKBVESupabaseStorage` subobject: upload bytes/file, download bytes/file, list, sign URL, remove, move, copy, public URL helper.
- **Database (PostgREST)** — `DbSelect` / `DbInsert` / `DbUpdate` / `DbDelete` / `DbUpsert` / `DbRpc` helpers; raw `RestRequest` for ad-hoc.
- **Edge Functions** — `InvokeFunction(name, body)` hits `/functions/v1/<name>` with bearer.
- **Chat** — `UKBVESupabaseChat` subobject: WebSocket client for the KBVE irc-gateway. JWT injected on upgrade, auto-PONG, exponential-backoff reconnect, IRC line parser + PRIVMSG envelope extraction.
- **DeveloperSettings** at _Project Settings → Plugins → KBVE Supabase_ — URLs, paths, persistence, refresh lead, timeout, OAuth loopback port range + HTML, chat URL + auto-join.
- **Blueprint-friendly** — every public method `UFUNCTION(BlueprintCallable)`, all delegates `BlueprintAssignable`.

## Add to a project

1. Copy or symlink this plugin into `Plugins/KBVESupabase` of the target `.uproject`.
2. Regenerate project files; open the editor.
3. _Project Settings → Plugins → KBVE Supabase_:
    - `Project URL` — `https://<ref>.supabase.co` (or self-hosted gateway).
    - `Anon Key` — public anon JWT from the Supabase dashboard.
4. Enable the plugin and restart.

The plugin names no backend of its own. Until both values are set `IsConfigured()` is false and every sign-in and request fails with "KBVESupabase not configured". The settings live in the game's `Config/DefaultKBVESupabase.ini`.

### KBVE games

A game on KBVE's own backend carries this in its `Config/DefaultKBVESupabase.ini`, with KBVE's public anon key (`apps/kbve/web/src/lib/supa-config.ts`):

```ini
[/Script/KBVESupabase.KBVESupabaseSettings]
ProjectURL="https://supabase.kbve.com"
AnonKey=<public anon key>
LoopbackSuccessURL="https://kbve.com/auth/success"
ChatURL="wss://chat.kbve.com/ws"
+ChatAutoJoinChannels=#general
```

## C++ usage

```cpp
#include "KBVESupabaseSubsystem.h"

UKBVESupabaseSubsystem* Sb = GetGameInstance()->GetSubsystem<UKBVESupabaseSubsystem>();
Sb->OnSignedIn.AddDynamic(this, &UMyClass::HandleSignedIn);
Sb->OnAuthError.AddDynamic(this, &UMyClass::HandleAuthError);

Sb->SignInWithPassword(TEXT("user@example.com"), TEXT("hunter2"));
```

After sign-in:

```cpp
const FKBVESupabaseSession& S = Sb->GetSession();
const FString Bearer = Sb->GetAccessToken();
const FString Username = S.User.KbveUsername;
```

## Blueprint usage

- `Get Game Instance Subsystem` → `KBVESupabaseSubsystem`.
- Call `Sign In With Password`, `Sign Up With Password`, `Sign In With Otp`, `Verify Otp`, `Sign Out`, etc.
- Bind delegates `On Signed In`, `On Signed Out`, `On Session Refreshed`, `On Auth Error`, `On Auth Status Changed`.

## OAuth flow (loopback)

`StartOAuthSignIn(Provider, Scopes)` runs the full RFC 8252 native-app flow:

1. Generate a random `state` for this sign-in.
2. Bind the first free port in the configured loopback range on `127.0.0.1` via the engine HttpServer; register a single `GET <CallbackPath>` route.
3. Open the system browser at `/auth/v1/authorize?provider=X&redirect_to=http://127.0.0.1:<port><path>?state=...`. GoTrue echoes no `state` of its own, so it travels in the redirect's query.
4. User auths with the provider; GoTrue redirects back with that `state` and the tokens in the URL fragment, which the served page re-sends as a query.
5. Plugin checks that a sign-in is active and that `state` is its own. Any other callback, loopback or deep link, is ignored and leaves the sign-in waiting.
6. The session is applied + persisted + `OnSignedIn` fires. The browser goes to `LoopbackSuccessURL`, or is shown `LoopbackSuccessHtml` when that is empty.

```cpp
UKBVESupabaseSubsystem* Sb = GetGameInstance()->GetSubsystem<UKBVESupabaseSubsystem>();
FKBVESupabaseOAuthStartResult Start = Sb->StartOAuthSignIn(EKBVESupabaseOAuthProvider::Discord, TEXT(""));
// Start.AuthorizeURL is the URL the browser was launched at — useful to log / display.
```

`CancelOAuthSignIn()` unbinds the route + drops the pending `state` without firing an error.

### Supabase project setup

Pre-register every loopback URL in the dashboard at _Auth → URL Configuration → Redirect URLs_, ending in `**` so the `?state=` query still matches. The plugin's default range is `3450-3460` so:

```
http://127.0.0.1:3450/auth/callback**
http://127.0.0.1:3451/auth/callback**
...
http://127.0.0.1:3460/auth/callback**
```

### Why a fixed range?

OS-assigned (`port 0`) means the redirect URI changes every launch, which forces a wildcard in Supabase (`http://127.0.0.1:*`). Many tenants don't allow wildcards, and macOS pops a firewall prompt on every new port. A small fixed range works once and stays quiet.

### Without loopback

`BuildOAuthAuthorizeURL(Provider, RedirectTo, Scopes)` still exists for cases where the redirect target is your own deep link / web callback. The hash-fragment implicit flow (`access_token` in URL fragment) only works in a browser — not from a loopback HTTP listener — so always pass `flow_type=pkce` when targeting the loopback yourself.

## OAuth capture: belt-and-suspenders (loopback + deep link)

`StartOAuthSignIn` opens the callback channel with automatic failover so the flow survives platforms where the engine HTTP server never actually listens (packaged macOS Shipping) or where a firewall blocks loopback:

1. **Layer A — FHttpServer loopback.** Binds `127.0.0.1:<port>` via `FHttpServerModule`, then **self-probes** by opening a throwaway client socket. Well-exercised on Windows + editor.
2. **Layer B — raw FSocket loopback.** If Layer A binds a route but never accepts (the macOS gap — the app logs "bound" but no socket listens), the plugin tears it down and brings up a raw `FTcpListener` on the same `3450-3460` range, serving a minimal HTTP/1.1 GET handler. Same `http://127.0.0.1:<port>/auth/callback` redirect, so **no extra Supabase config**.
3. **Layer C — custom URL scheme deep link.** If neither loopback opens a socket, the redirect handed to Supabase becomes `<DeepLinkScheme>://auth/callback` (default `kbve://auth/callback`). macOS delivers it natively via the Apple Event Manager (`kAEGetURL`), sidestepping loopback + firewall entirely; Windows relaunches with the URL on the command line.

Settings (_Project Settings → Plugins → KBVE Supabase → OAuth Deep Link_):

| Key                       | Default | Purpose                                                                                                          |
| ------------------------- | ------- | ---------------------------------------------------------------------------------------------------------------- |
| `DeepLinkScheme`          | `kbve`  | Scheme for the Layer C redirect. Set a per-game value (e.g. `chuckrpg`) to avoid collisions between KBVE titles. |
| `bEnableDeepLinkFallback` | `True`  | Allow Layer C when both loopbacks fail.                                                                          |
| `bPreferDeepLink`         | `False` | Skip loopback entirely; always use the scheme.                                                                   |

### Diagnosing the macOS loopback gap

At the login screen, on the Mac:

```
lsof -nP -iTCP -sTCP:LISTEN | grep -E '34(5[0-9]|60)'
```

- **Nothing listening** → `FHttpServerModule` is not opening the socket; Layer B (raw socket) now covers this automatically.
- **Listening on 3451 not 3450** → a double-launch race; the redirect tracks the bound port, so it still completes.

### Supabase setup for deep link

Allowlist the scheme URI alongside the loopback range at _Auth → URL Configuration → Redirect URLs_:

```
kbve://auth/callback**
```

### Registering the scheme with the OS

**macOS** — add to the packaged app's `Info.plist` (`<App>.app/Contents/Info.plist`), or the project's Mac packaging template:

```xml
<key>CFBundleURLTypes</key>
<array>
  <dict>
    <key>CFBundleURLName</key>
    <string>com.kbve.oauth</string>
    <key>CFBundleURLSchemes</key>
    <array>
      <string>kbve</string>
    </array>
  </dict>
</array>
```

**Windows** — register the scheme in `HKCU\Software\Classes\kbve` at install time (`URL Protocol` empty value + `shell\open\command` → `"<Game>.exe" "%1"`). The module parses the relaunch URL off the command line.

> The plugin code (probe, raw socket, Apple Event handler, command-line parse) ships ready. The OS registration above and the Supabase allowlist entry are environment steps that must be applied per build/tenant.

## Database (PostgREST) helpers

```cpp
// SELECT
Sb->DbSelect(TEXT("profiles"),
    TEXT("select=username,avatar_url&id=eq.") + Sb->GetUser().Id,
    FKBVESupabaseStringCallback::CreateUObject(this, &UMyClass::OnProfile));

// INSERT (returns inserted row)
Sb->DbInsert(TEXT("scores"),
    TEXT("{\"player\":\"...\",\"score\":1234}"),
    /*bReturnRepresentation=*/true, Cb);

// UPDATE
Sb->DbUpdate(TEXT("profiles"),
    TEXT("id=eq.") + Sb->GetUser().Id,
    TEXT("{\"avatar_url\":\"https://...\"}"),
    /*bReturnRepresentation=*/false, Cb);

// DELETE
Sb->DbDelete(TEXT("invites"), TEXT("token=eq.xyz"), Cb);

// UPSERT
Sb->DbUpsert(TEXT("profiles"), Body, TEXT("id"), /*bReturnRepresentation=*/true, Cb);

// RPC
Sb->DbRpc(TEXT("get_leaderboard"), TEXT("{\"limit\":10}"), Cb);
```

All Db helpers route through `DispatchAuthedRequest` — `apikey` + bearer, auto-refresh + retry on 401.

## Edge Functions

```cpp
Sb->InvokeFunction(TEXT("hello-world"),
    TEXT("{\"name\":\"chuck\"}"),
    FKBVESupabaseStringCallback::CreateUObject(this, &UMyClass::OnFnReply));
```

Hits `<ProjectURL>/functions/v1/hello-world` with bearer + `application/json`.

## Storage

```cpp
UKBVESupabaseStorage* S = Sb->GetStorage();

// Upload raw bytes
S->UploadBytes(TEXT("avatars"), TEXT("user.png"), Bytes, TEXT("image/png"), /*bUpsert=*/true, Cb);

// Upload a local file (auto-detects content type by extension)
S->UploadFile(TEXT("avatars"), TEXT("user.png"), FullDiskPath, FString(), true, Cb);

// Download bytes
S->Download(TEXT("avatars"), TEXT("user.png"),
    FKBVESupabaseBytesCallback::CreateUObject(this, &UMyClass::OnBytes));

// Download to disk
S->DownloadToFile(TEXT("avatars"), TEXT("user.png"), TargetDiskPath, SimpleCb);

// Create a signed URL (valid for 1 hour)
S->CreateSignedURL(TEXT("avatars"), TEXT("user.png"), 3600, Cb);

// Public bucket URL (no request — built locally)
FString PublicURL = S->GetPublicURL(TEXT("public-art"), TEXT("logo.png"));

// List, remove, move, copy also available.
```

## Generic REST helper

`RestRequest(verb, endpoint, body, callback)` is raw passthrough — `apikey` + bearer only, no auto-refresh, no retry. Endpoints beginning with `/auth/` go to GoTrue; everything else goes to PostgREST. Use the typed helpers above for managed behavior.

## Chat (irc-gateway WebSocket)

Wraps the KBVE chat gateway at the configured `ChatURL`; with none set, `Connect()` reports an error. The plugin sends the active Supabase access token as `Authorization: Bearer ...` on the WS upgrade; the gateway derives the IRC nick from the JWT (`kbve_username`) and pre-registers the user, so the client only needs to JOIN / PRIVMSG / PART.

```cpp
UKBVESupabaseChat* Chat = Sb->GetChat();

Chat->OnConnected.AddDynamic(this, &UMyClass::HandleChatConnected);
Chat->OnMessage.AddDynamic(this, &UMyClass::HandleChatMessage);
Chat->OnStatusChanged.AddDynamic(this, &UMyClass::HandleChatStatus);

Chat->Connect();                       // uses access_token + Settings.ChatURL
// after OnConnected fires, auto-join channels from Settings.ChatAutoJoinChannels
Chat->JoinChannel(TEXT("#world-events"));
Chat->SendPrivMsg(TEXT("#global"), TEXT("hello from UE"));
```

### Message envelope

PRIVMSG bodies sent by the gateway follow the form `[KIND] sender@platform: content`. The plugin's `ExtractChatMessage` splits them into `FKBVEChatMessage`:

| Field    | Example                    |
| -------- | -------------------------- |
| Channel  | `#global`                  |
| Nick     | `Player1`                  |
| Sender   | `Player1`                  |
| Platform | `discord`                  |
| Kind     | `CHAT`, `EVENT:KILL`, ...  |
| Body     | `hello`                    |
| bIsEvent | `Kind.StartsWith("EVENT")` |

Raw IRC lines are also exposed via `OnRawLine` (`FKBVEChatIrcLine` — Prefix / Sender / Command / Params / Trailing) for clients that want full control.

### Auto-reconnect

`bChatAutoReconnect` is on by default. On close or error, the plugin retries with `ChatReconnectInitialDelaySeconds × 2^attempt` backoff, capped at `ChatReconnectMaxDelaySeconds`. Call `Disconnect()` explicitly to stop reconnecting.

### Token transport

By default the JWT is sent as `Authorization: Bearer <jwt>` on the WS upgrade. If the platform / proxy strips custom headers on Upgrade (some setups do), flip `bChatTokenInQueryParam = true` in Settings — the plugin will append `?token=<jwt>` to the URL instead. Both modes are accepted by the irc-gateway (header wins if both are present). The query-string path can leak the token into proxy / access logs, so prefer the header.

### Sign-out behaviour

`SignOut()` calls `Chat->Disconnect()` so the WS doesn't outlive the session.

## JWT decode

```cpp
FKBVESupabaseJWTClaims Claims;
if (Sb->DecodeAccessTokenClaims(Claims)) {
    UE_LOG(LogTemp, Log, TEXT("Signed in as %s (role %s)"), *Claims.Sub, *Claims.Role);
}
FDateTime ExpiresAt = Sb->GetAccessTokenExpiresAt();
```

`Decode` does **not** verify the signature — Supabase enforces signature server-side. Use the claims for UX hints only, never for security gating.

## Session file

- Path: `FPaths::ProjectSavedDir() / KBVESupabase / <slug>.session.json`.
- Slug: `Project Settings → ProjectSlug`, or auto-hash of `ProjectURL`.
- Set `Persist Session = false` in settings to keep tokens memory-only.
- Encrypted with AES-256-GCM under a random key made on first use, at `FPlatformProcess::UserSettingsDir() / KBVESupabase / session.key` (mode `0600` on Mac and Linux). A copied `Saved` directory or a backup of it opens for nobody else; another program running as the same OS user can still read both.
- A plain JSON file left by an older version is read once and rewritten encrypted. A file that does not open is ignored, and the user signs in again.

## Dependencies

`Core`, `CoreUObject`, `Engine`, `HTTP`, `HTTPServer`, `Json`, `JsonUtilities`, `DeveloperSettings`, `WebSockets`; private: `Sockets`, `Networking`, and the engine's own `OpenSSL` for the session file (SHA-256 is a self-contained FIPS 180-4 reference impl in `KBVESupabasePKCE.cpp`).

## KBVESupabaseUI module

Gives the widgets of the `KBVEUI` plugin their backend. `KBVESupabaseUI::MakeAuthProvider(Subsystem)` returns the `IKBVEAuthProvider` that `SKBVELoginWidget` and `SKBVEAccountPanel` take, `KBVESupabaseUI::MakeChatClient(Subsystem)` the `IKBVEChatClient` for `SKBVEChatPanel`. The core `KBVESupabase` module does not depend on Slate.

## Linking to ROWS

The `ROWSupabase` module links a KBVESupabase sign-in to a **ROWS** session. It ships in the `KBVEROWS` plugin, which requires this one; this plugin does not need ROWS.

On `UKBVESupabaseSubsystem::OnSignedIn`, `USupabaseRowsBridgeSubsystem`:

1. `UROWSAuthSubsystem::AdoptSupabaseSession(AccessToken, User.Id, User.KbveUsername)` stores the JWT in the ROWS core, so every later ROWS request carries `Authorization: Bearer <token>`, and calls
2. `UROWSAuthSubsystem::ExternalLoginAndCreateSession(AccessToken)`, which mints a ROWS `UserSessionGUID` against `POST /api/Users/ExternalLoginAndCreateSession`. `OnLoginSuccess` fires only with that GUID.

The resulting GUID is surfaced via `OnSupabaseRowsLinked`; failures via `OnSupabaseRowsLinkFailed`. `OnSessionRefreshed` swaps the new JWT into the ROWS bearer. Sign-out clears the ROWS Supabase session.

```cpp
auto* Bridge = GetGameInstance()->GetSubsystem<USupabaseRowsBridgeSubsystem>();
Bridge->OnSupabaseRowsLinked.AddDynamic(this, &UMyHud::HandleRowsReady);    // FString UserSessionGUID
Bridge->OnSupabaseRowsLinkFailed.AddDynamic(this, &UMyHud::HandleRowsError); // FString ErrorMessage

auto* Sb = GetGameInstance()->GetSubsystem<UKBVESupabaseSubsystem>();
Sb->SignInWithPassword(Email, Password); // or StartOAuthSignIn(...)
```

The bridge auto-links on sign-in. For a session restored from a persisted refresh token, drive it manually with `Bridge->LinkCurrentSupabaseSession()`. `SetAutoLinkEnabled(false)` disables the automatic `OnSignedIn` hook.

## License

[Sustainable Use License](https://kbve.com/legal/sul/) — see [LICENSE](LICENSE). Commercial use is under the [KBVE Enterprise License](https://kbve.com/legal/enterprise/).
