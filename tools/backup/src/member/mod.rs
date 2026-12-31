//! Which inventory member this machine is, and its home, on macOS, Windows or Linux.

pub mod seal;
pub mod upload;

use anyhow::{Context, Result, bail};
use std::net::{IpAddr, UdpSocket};
use std::path::{Path, PathBuf};

pub struct Member {
    pub name: String,
    pub address: IpAddr,
}

pub struct Inventory {
    pub hub: (IpAddr, u16),
    pub members: Vec<Member>,
}

pub fn inventory(path: &Path) -> Result<Inventory> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let doc: toml::Table = text.parse().with_context(|| path.display().to_string())?;
    let port = doc
        .get("network")
        .and_then(|n| n.get("port"))
        .and_then(toml::Value::as_integer)
        .context("network.port")?;
    let entries = |key: &str| -> Result<Vec<Member>> {
        let Some(list) = doc.get(key).and_then(toml::Value::as_array) else {
            return Ok(Vec::new());
        };
        list.iter()
            .map(|m| {
                let field = |f: &str| m.get(f).and_then(toml::Value::as_str);
                Ok(Member {
                    name: field("name").context("a member has no name")?.to_owned(),
                    address: field("address")
                        .context("a member has no address")?
                        .parse()?,
                })
            })
            .collect()
    };
    let hub = entries("hub")?
        .into_iter()
        .next()
        .context("the inventory has no hub")?;
    Ok(Inventory {
        hub: (hub.address, u16::try_from(port)?),
        members: entries("member")?,
    })
}

/// This machine's member: `KBVE_MEMBER`, else the member whose wg address it
/// routes the hub through (a UDP connect only picks a route; nothing is sent),
/// else the one whose key `wg:join` left in `keys`.
pub fn whoami(inv: &Inventory, keys: &Path) -> Result<String> {
    let known = |n: &str| inv.members.iter().any(|m| m.name == n);
    if let Ok(name) = std::env::var("KBVE_MEMBER") {
        if !known(&name) {
            bail!("KBVE_MEMBER={name} is not in the inventory");
        }
        return Ok(name);
    }
    if let Some(m) = by_address(inv) {
        return Ok(m);
    }
    let mut joined: Vec<String> = std::fs::read_dir(keys)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".key").map(str::to_owned)
        })
        .filter(|n| known(n))
        .collect();
    joined.sort();
    match joined.as_slice() {
        [one] => Ok(one.clone()),
        [] => bail!(
            "not on wg and no member key in {}: pass --member NAME or set KBVE_MEMBER",
            keys.display()
        ),
        many => bail!(
            "{} holds keys for {}: pass --member NAME",
            keys.display(),
            many.join(", ")
        ),
    }
}

fn by_address(inv: &Inventory) -> Option<String> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(inv.hub).ok()?;
    let ours = socket.local_addr().ok()?.ip();
    inv.members
        .iter()
        .find(|m| m.address == ours)
        .map(|m| m.name.clone())
}

/// Where `wg:join` keeps this machine's key.
pub fn keys_dir() -> Result<PathBuf> {
    Ok(match std::env::var_os("KBVE_WG_DIR") {
        Some(d) => PathBuf::from(d),
        None => home()?.join(".config/kbve/wg"),
    })
}

pub fn home() -> Result<PathBuf> {
    std::env::home_dir().context("no home directory")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inv() -> Inventory {
        inventory(&Path::new(env!("CARGO_MANIFEST_DIR")).join("inventory.toml")).unwrap()
    }

    #[test]
    fn a_wg_join_key_names_the_member() {
        if std::env::var_os("KBVE_MEMBER").is_some() || by_address(&inv()).is_some() {
            return;
        }
        let keys = tempfile::tempdir().unwrap();
        assert!(whoami(&inv(), keys.path()).is_err(), "no key, no member");
        std::fs::write(keys.path().join("kbve.conf"), "").unwrap();
        std::fs::write(keys.path().join("stranger.key"), "").unwrap();
        std::fs::write(keys.path().join("host-d.key"), "").unwrap();
        assert_eq!(whoami(&inv(), keys.path()).unwrap(), "host-d");
        std::fs::write(keys.path().join("host-c.key"), "").unwrap();
        assert!(whoami(&inv(), keys.path()).is_err(), "two members' keys");
    }

    #[test]
    fn the_sample_inventory_reads() {
        let inv = inv();
        assert_eq!(inv.hub.1, 51820);
        for name in ["host-a", "host-b", "host-c", "host-d"] {
            assert!(inv.members.iter().any(|m| m.name == name), "{name}");
        }
    }
}
