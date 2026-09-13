# kbve-mmorpg

Agones Fleet for the mmorpg dedicated server, plus the Service and HTTPRoute
that put it behind `mmorpg.kbve.com`.

## The netcode secret

The Fleet requires a secret named `kbve-mmorpg-netcode` with a `private-key`
key. It is **not** optional, and the server refuses to start without it whenever
an Agones sidecar is present.

That key signs every `ConnectToken`. A player's identity travels inside the
token, in netcode's signed `user_data`, which is what stops a client renaming
itself — and that only holds while the signature cannot be forged. The fallback
it replaces is `DEV_PRIVATE_KEY` in `crates/bevy_kbve_net/src/net_config.rs`:
thirty-two zero bytes, in public source. A server running on it accepts a token
anyone can mint, naming any account.

Generate and seal one (needs `kubeseal` and access to the cluster):

```sh
kubectl create secret generic kbve-mmorpg-netcode \
    --namespace kbve-mmorpg \
    --from-literal=private-key="$(openssl rand -hex 32)" \
    --dry-run=client -o yaml \
  | kubeseal --format yaml --controller-namespace kube-system \
  > apps/kube/agones/kbve-mmorpg/manifests/sealed-kbve-mmorpg-netcode.yaml
```

Commit the sealed file. Never commit the plain secret, and do not echo the key
into a shell history — the command above pipes it straight through.

Rotating it invalidates tokens already in flight. They last five minutes
(`TOKEN_TTL_SECS`), so a rotation costs at most one retry to anyone mid-join;
the client retries on its own with backoff.

## Replicas

`fleet.yaml` says `replicas: 0` and the FleetAutoscaler pins `minReplicas: 1`.
That is deliberate, and `application.yaml` carries an `ignoreDifferences` entry
for `/spec/replicas` so ArgoCD does not fight the autoscaler over it.
