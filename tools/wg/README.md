# wg

The WireGuard network our machines and clusters join, written down once in
`inventory.toml`. The hub's peer list, each machine's tunnel config and the DNS
records are all generated from it, so a new member is one entry rather than an
edit in four places that can disagree.

> The `inventory.toml` in this folder is an **invented example**: a
> `10.200.0.0/16` overlay, the `wg.example.test` zone, a hub endpoint in the
> `203.0.113.0/24` documentation range and made-up keys. It gives the checks and
> the tests something to run on. Keep the real inventory outside the repo and
> point every task at it with `WG_INVENTORY`.

## Use your own inventory

```sh
export WG_INVENTORY=$HOME/.config/kbve/wg/inventory.toml
export WG_PEERS_PATCH=$HOME/.config/kbve/wg/wireguard-wg0-peers.yaml
moon run wg:check
```

| Variable               | Read by                                    | Meaning                                                                                                                            |
| ---------------------- | ------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------- |
| `WG_INVENTORY`         | every script                               | The inventory to read. Default: the example here. `check.sh` and `read.sh` also take it as their first argument.                   |
| `WG_PEERS_PATCH`       | `hub.sh`, `check.sh`                       | Where the hub's Talos peer list is written and checked. Default `kube/talos/patches/wireguard-wg0-peers.yaml`, from the repo root. |
| `WG_DNS_ZONE`          | `dns.sh`                                   | The Cloudflare zone, when it is not the inventory's zone minus its first label (`wg.example.test` -> `example.test`).              |
| `CLOUDFLARE_API_TOKEN` | `dns.sh`                                   | A token with DNS edit on that zone. Read from the environment, never printed.                                                      |
| `KBVE_WG_DIR`          | `join.sh`, `config.sh`, `up.sh`, `cert.sh` | Where this machine keeps its private keys, tunnel config and certificate. Default `~/.config/kbve/wg`.                             |
| `KBVE_WG_CONF`         | `up.sh`                                    | The tunnel config to bring up. Default `$KBVE_WG_DIR/kbve.conf`.                                                                   |

The inventory and the peer list are a pair. `check` compares the two whenever
the peer list exists, so set `WG_INVENTORY` and `WG_PEERS_PATCH` together; where
there is no peer list it says so on stderr and checks the inventory alone.

## The plan

- `[network]` fixes the range, a `/16` such as `10.200.0.0/16`, the `zone` every
  machine is named under, and the WireGuard `port`. The checks read the range
  from here; nothing else pins it.
- Each `[[block]]` is a `/24` inside the range, one per site. The block named
  `members` holds the machines.
- A `[[hub]]` is a cluster's WireGuard node: `.1` of its block, with a public
  `endpoint` (`host:port`).
- A `[[member]]` is a machine in the `members` block, `.2` to `.254`.
- A `[[retired]]` entry keeps a retired machine's address, so it is never
  handed to another one. Addresses are for life.
- Names are lowercase letters, digits and dashes, start with a letter and run
  to 32 characters. A public key is a 44-character base64 WireGuard key, and
  only the public half is ever written here.

## Tasks

| Task                           | What it does                                                                               | Needs                                |
| ------------------------------ | ------------------------------------------------------------------------------------------ | ------------------------------------ |
| `moon run wg:check`            | Validates the inventory, and the hub's peer list when there is one. Runs in CI.            | `sh`, `awk`                          |
| `moon run wg:test`             | Runs the checks and the scripts on throwaway inventories. Runs in CI.                      | `sh`, `awk`; `jq` for the DNS case   |
| `moon run wg:join -- <name>`   | Makes this machine's key pair and prints the entry to add to the inventory.                | `wg`                                 |
| `moon run wg:config -- <name>` | Writes this machine's tunnel config from the inventory and its key.                        |                                      |
| `moon run wg:up`               | Brings the tunnel up unless the hub's kube API already answers through it.                 | `nc`, `wg-quick`, `sudo`             |
| `moon run wg:hub`              | Rewrites the hub's Talos peer list from the inventory (`hub.sh --check` only compares).    |                                      |
| `moon run wg:dns [-- --apply]` | Makes the zone's Cloudflare A records match the inventory. A dry run unless `--apply`.     | `curl`, `jq`, `CLOUDFLARE_API_TOKEN` |
| `moon run wg:cert`             | Copies the zone's wildcard certificate (`wg-wildcard-tls`, namespace `wg`) from a cluster. | `kubectl`, `openssl`                 |

The scripts are POSIX `sh` and `awk`; `test.sh` passes under dash with mawk,
busybox, and bash with gawk. Only `check` and `test` run in CI; nothing
schedules the rest.

## Adding a machine

1. On the machine: `moon run wg:join -- laptop-d` prints a `[[member]]` entry
   with the next address nobody has held and the machine's public key. The
   private key stays in `$KBVE_WG_DIR`.
2. Add the entry to the inventory and run `moon run wg:check`.
3. `moon run wg:config -- laptop-d`, then `moon run wg:up`.
4. For the hub, `moon run wg:hub` rewrites its peer list; apply it with the
   `talosctl` command in the file's header. `moon run wg:dns -- --apply`
   brings the DNS records in line.
