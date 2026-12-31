# godot-supabase

Sign-in with a KBVE account for Godot 4.8 apps. The work is in
`crates/bevy_supa`, which RareIcon signs in with too; this adds a node, a place
to keep the session and a way back from the browser.

```gdscript
var account := KbveAccount.new()
account.changed.connect(_draw_account)
account.failed.connect(func(why: String) -> void: print(why))
add_child(account)
account.sign_in("discord")
```

`account.details()` has the KBVE username, email, linked providers and the date
the account was made, for an account page. All of it comes with the session, so
showing it asks the server nothing.

## Adding it to an app

1. Depend on `godot-supabase` in the app's GDExtension crate and name it once,
   `use godot_supabase as _;`, so the linker keeps its class.
2. Link `addon/` to `res://addons/kbve_supabase` and enable the plugin.
3. Set `kbve/supabase/app_link` in the project to `kbve://<app>/auth/callback`.
   The sign-in server allows every `kbve://` link already.

## How it signs in

- By one-time code (PKCE). The link the browser opens holds a code that is
  useless without a secret this app kept, so another app that claims the same
  link gains nothing.
- On Android the browser returns by that link. On a desktop it returns to a port
  on 127.0.0.1 that is open for one sign-in.
- The session is in `kbve_account.json` in the app's own directory, readable by
  the app alone and not encrypted. Turn the app's backup off.
- A link that does not work leaves the sign-in open for the real one for 15
  minutes, as any app can send one.
- With no network a person stays signed in; only the sign-in server's own refusal
  of the token signs them out.
- Signing out ends this app's session and no other. With no network it is gone
  from the device, but the server is not told.
