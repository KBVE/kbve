//! TAP device manager for persistent Firecracker endpoints.
//!
//! Creates `/dev/net/tun` devices in the pod netns, assigns the host-side
//! IP, and tears them down when the VM goes away. Also handles one-time
//! pod-level setup: IP forwarding, NAT MASQUERADE to the VPN tunnel, and
//! FORWARD-chain ACCEPT rules for VM ↔ tunnel traffic, behind a reject of
//! every private destination.
//!
// Integrated into the VM lifecycle in Phase 2c; until then, the
// public surface is unused by the binary itself.
#![allow(dead_code)]
//!
//! ## Approach
//!
//! We shell out to `ip` and `iptables`. This matches the house style in
//! `firecracker-ctl` (firecracker + jailer are invoked as subprocesses)
//! and keeps the diff small. If this becomes brittle we can swap to
//! `rtnetlink` later.
//!
//! ## Testability
//!
//! The command-assembly helpers (`build_*`) are pure functions that
//! return `Vec<String>` argument lists — they're unit-tested without
//! spawning any processes. The execution wrappers (`run_ip`, `run_iptables`,
//! `create_tap`, etc.) are thin enough that their correctness is verified
//! by integration tests in the cluster rather than here.

use crate::persistent::IpAllocation;
use std::net::Ipv4Addr;

/// TAP interface name prefix. Kept short so that `fctap-{index}` fits
/// the 15-char IFNAMSIZ limit even with the largest pool index we can
/// produce (uint32 → 10 digits, plus `fctap-` = 16 chars; in practice
/// the pool caps at 16384 = 5 digits so we're well under).
pub const TAP_PREFIX: &str = "fctap-";

/// Routing-rule priority for the VM-subnet → main-table override. Must
/// be < Gluetun's own pref 99 (which routes 172.16.0.0/12 via eth0).
pub const VM_RETURN_RULE_PREF: u32 = 50;

/// Errors surfacing from TAP / iptables plumbing.
#[derive(Debug)]
pub enum TapError {
    /// Failed to spawn the external command (binary missing, permission, etc.).
    Spawn {
        program: String,
        source: std::io::Error,
    },
    /// The external command ran but exited non-zero.
    CommandFailed {
        program: String,
        args: Vec<String>,
        exit_code: Option<i32>,
        stderr: String,
    },
    /// Allocation produced a TAP name that exceeds IFNAMSIZ.
    NameTooLong(String),
}

impl std::fmt::Display for TapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TapError::Spawn { program, source } => {
                write!(f, "failed to spawn {program}: {source}")
            }
            TapError::CommandFailed {
                program,
                args,
                exit_code,
                stderr,
            } => {
                let code = exit_code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "?".into());
                write!(
                    f,
                    "{program} {args:?} exited with {code}: {}",
                    stderr.trim()
                )
            }
            TapError::NameTooLong(n) => write!(f, "TAP name {n:?} exceeds IFNAMSIZ (15)"),
        }
    }
}

impl std::error::Error for TapError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TapError::Spawn { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Compile-time upper bound on Linux interface names (IFNAMSIZ is 16
/// including the terminating NUL).
const IFNAMSIZ_LIMIT: usize = 15;

/// Build the TAP interface name for a given pool slot.
pub fn tap_name(slot: u32) -> Result<String, TapError> {
    let n = format!("{TAP_PREFIX}{slot}");
    if n.len() > IFNAMSIZ_LIMIT {
        return Err(TapError::NameTooLong(n));
    }
    Ok(n)
}

/// Handle to a live TAP device. Keep this alive for the lifetime of the
/// VM; dropping it does NOT tear the TAP down — callers must invoke
/// `TapManager::destroy` explicitly so errors can be surfaced.
#[derive(Debug, Clone)]
pub struct TapDevice {
    pub name: String,
    pub host_ip: Ipv4Addr,
    pub guest_ip: Ipv4Addr,
    pub prefix_len: u8,
}

/// Configuration for the TAP manager. All fields come from env vars
/// so operators can override defaults without rebuilding.
#[derive(Debug, Clone)]
pub struct TapConfig {
    /// UID that the Firecracker jailer runs as. The TAP device is
    /// chowned to this UID so the jailer can open it without CAP_NET_ADMIN
    /// inside the jail.
    pub jailer_uid: u32,
    /// VPN tunnel interface (e.g. `wg0` for WireGuard). VM egress is
    /// MASQUERADE'd out this interface.
    pub tunnel_iface: String,
    /// CIDR of the VM subnet pool (e.g. `172.18.0.0/16`). Used as
    /// the `-s` match for the NAT + FORWARD rules.
    pub vm_subnet: String,
}

impl TapConfig {
    /// Load TAP config from environment variables with sensible defaults.
    pub fn from_env() -> Self {
        let jailer_uid = std::env::var("FC_JAILER_UID")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(10001);
        let tunnel_iface = std::env::var("FC_TUNNEL_IFACE").unwrap_or_else(|_| "wg0".to_string());
        let vm_subnet =
            std::env::var("FC_PERSISTENT_SUBNET").unwrap_or_else(|_| "172.18.0.0/16".to_string());
        Self {
            jailer_uid,
            tunnel_iface,
            vm_subnet,
        }
    }
}

// ---------------------------------------------------------------------------
// Pure command-assembly helpers (unit-tested)
// ---------------------------------------------------------------------------

/// `ip tuntap add dev {name} mode tap user {uid}` — create the TAP.
pub fn build_tap_create(name: &str, jailer_uid: u32) -> Vec<String> {
    vec![
        "tuntap".into(),
        "add".into(),
        "dev".into(),
        name.into(),
        "mode".into(),
        "tap".into(),
        "user".into(),
        jailer_uid.to_string(),
    ]
}

/// `ip addr add {host_ip}/{prefix} dev {name}` — assign the host-side IP.
pub fn build_addr_add(name: &str, host_ip: Ipv4Addr, prefix_len: u8) -> Vec<String> {
    vec![
        "addr".into(),
        "add".into(),
        format!("{host_ip}/{prefix_len}"),
        "dev".into(),
        name.into(),
    ]
}

/// `ip link set dev {name} up` — bring the TAP up.
pub fn build_link_up(name: &str) -> Vec<String> {
    vec![
        "link".into(),
        "set".into(),
        "dev".into(),
        name.into(),
        "up".into(),
    ]
}

/// `ip link del dev {name}` — delete the TAP (removes IP + state atomically).
pub fn build_link_del(name: &str) -> Vec<String> {
    vec!["link".into(), "del".into(), "dev".into(), name.into()]
}

/// NAT MASQUERADE rule for VM egress: rewrite source IP of outbound
/// packets from the VM subnet to the tunnel interface's address so
/// the VPN provider sees the tunnel peer rather than a 172.18.* source.
pub fn build_nat_masquerade(vm_subnet: &str, tunnel_iface: &str) -> Vec<String> {
    vec![
        "-t".into(),
        "nat".into(),
        "-A".into(),
        "POSTROUTING".into(),
        "-s".into(),
        vm_subnet.into(),
        "-o".into(),
        tunnel_iface.into(),
        "-j".into(),
        "MASQUERADE".into(),
    ]
}

/// Check variant of the NAT MASQUERADE rule. `iptables -C` returns
/// exit 0 if the rule exists, 1 otherwise — we use it to make the
/// install idempotent without duplicating rules on restart.
pub fn build_nat_masquerade_check(vm_subnet: &str, tunnel_iface: &str) -> Vec<String> {
    let mut v = build_nat_masquerade(vm_subnet, tunnel_iface);
    // Replace -A with -C
    if let Some(a) = v.iter_mut().find(|s| s.as_str() == "-A") {
        *a = "-C".into();
    }
    v
}

/// FORWARD rule allowing outbound traffic from the VM subnet onto the
/// tunnel interface.
pub fn build_forward_out(vm_subnet: &str, tunnel_iface: &str) -> Vec<String> {
    vec![
        "-A".into(),
        "FORWARD".into(),
        "-s".into(),
        vm_subnet.into(),
        "-o".into(),
        tunnel_iface.into(),
        "-j".into(),
        "ACCEPT".into(),
    ]
}

pub fn build_forward_out_check(vm_subnet: &str, tunnel_iface: &str) -> Vec<String> {
    let mut v = build_forward_out(vm_subnet, tunnel_iface);
    if let Some(a) = v.iter_mut().find(|s| s.as_str() == "-A") {
        *a = "-C".into();
    }
    v
}

/// FORWARD rule allowing reply traffic from the tunnel back to the
/// VM subnet when the VM initiated the flow. `--ctstate` is the modern
/// conntrack match; `--state` is still accepted by most distros for
/// compatibility.
pub fn build_forward_return(vm_subnet: &str, tunnel_iface: &str) -> Vec<String> {
    vec![
        "-A".into(),
        "FORWARD".into(),
        "-i".into(),
        tunnel_iface.into(),
        "-d".into(),
        vm_subnet.into(),
        "-m".into(),
        "state".into(),
        "--state".into(),
        "ESTABLISHED,RELATED".into(),
        "-j".into(),
        "ACCEPT".into(),
    ]
}

pub fn build_forward_return_check(vm_subnet: &str, tunnel_iface: &str) -> Vec<String> {
    let mut v = build_forward_return(vm_subnet, tunnel_iface);
    if let Some(a) = v.iter_mut().find(|s| s.as_str() == "-A") {
        *a = "-C".into();
    }
    v
}

/// Destinations a VM may never reach, whatever the egress interface. On the
/// direct pod eth0 is the cluster network itself, so without this fence a
/// guest could reach every Service and pod the NetworkPolicy lets through.
/// The VM pool sits inside 172.16.0.0/12, which also keeps guests apart.
pub const PRIVATE_DESTINATIONS: [&str; 6] = [
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "169.254.0.0/16",
    "100.64.0.0/10",
    "127.0.0.0/8",
];

pub fn build_forward_reject_private(vm_subnet: &str, destination: &str) -> Vec<String> {
    vec![
        "-I".into(),
        "FORWARD".into(),
        "-s".into(),
        vm_subnet.into(),
        "-d".into(),
        destination.into(),
        "-j".into(),
        "REJECT".into(),
        "--reject-with".into(),
        "icmp-net-unreachable".into(),
    ]
}

pub fn build_forward_reject_private_check(vm_subnet: &str, destination: &str) -> Vec<String> {
    let mut v = build_forward_reject_private(vm_subnet, destination);
    v[0] = "-C".into();
    v
}

/// Guests reach the host only in reply: the prober and proxy open every flow
/// from this side, and the API listens on 0.0.0.0, so a guest that could open
/// one would be able to drive firecracker-ctl itself.
pub fn build_input_replies(vm_subnet: &str) -> Vec<String> {
    vec![
        "-I".into(),
        "INPUT".into(),
        "-s".into(),
        vm_subnet.into(),
        "-m".into(),
        "state".into(),
        "--state".into(),
        "ESTABLISHED,RELATED".into(),
        "-j".into(),
        "ACCEPT".into(),
    ]
}

pub fn build_input_replies_check(vm_subnet: &str) -> Vec<String> {
    let mut v = build_input_replies(vm_subnet);
    v[0] = "-C".into();
    v
}

/// The negated match keeps this disjoint from the replies ACCEPT, so the two
/// hold in either order. An explicit REJECT because the direct pod's INPUT
/// policy is ACCEPT.
pub fn build_input_reject_new(vm_subnet: &str) -> Vec<String> {
    vec![
        "-I".into(),
        "INPUT".into(),
        "-s".into(),
        vm_subnet.into(),
        "-m".into(),
        "state".into(),
        "!".into(),
        "--state".into(),
        "ESTABLISHED,RELATED".into(),
        "-j".into(),
        "REJECT".into(),
        "--reject-with".into(),
        "icmp-port-unreachable".into(),
    ]
}

pub fn build_input_reject_new_check(vm_subnet: &str) -> Vec<String> {
    let mut v = build_input_reject_new(vm_subnet);
    v[0] = "-C".into();
    v
}

/// The broad INPUT accept earlier releases installed; removed so a container
/// restarted into an old netns converges.
pub fn build_input_accept_legacy_delete(vm_subnet: &str) -> Vec<String> {
    vec![
        "-D".into(),
        "INPUT".into(),
        "-s".into(),
        vm_subnet.into(),
        "-j".into(),
        "ACCEPT".into(),
    ]
}

pub fn build_input_accept_legacy_check(vm_subnet: &str) -> Vec<String> {
    let mut v = build_input_accept_legacy_delete(vm_subnet);
    v[0] = "-C".into();
    v
}

/// Allow OUTPUT to the VM subnet. Without this the pod's OUTPUT chain (DROP
/// policy on firecracker-ctl-net via Gluetun) silently drops every prober /
/// proxy SYN heading for the guest; TAP TX stays at 0 and endpoints sit in
/// `Starting` forever.
pub fn build_output_accept(vm_subnet: &str) -> Vec<String> {
    vec![
        "-I".into(),
        "OUTPUT".into(),
        "-d".into(),
        vm_subnet.into(),
        "-j".into(),
        "ACCEPT".into(),
    ]
}

pub fn build_output_accept_check(vm_subnet: &str) -> Vec<String> {
    vec![
        "-C".into(),
        "OUTPUT".into(),
        "-d".into(),
        vm_subnet.into(),
        "-j".into(),
        "ACCEPT".into(),
    ]
}

// Gluetun installs `from all to 172.16.0.0/12 lookup 199` at pref 99 and
// table 199 routes 172.16.0.0/12 via eth0. That swallows VM-bound return
// traffic (the VM subnet is inside 172.16/12), so DNS replies from
// upstream egress the pod through cluster CNI instead of reaching
// fctap-N. Inserting a higher-priority rule that sends VM-subnet
// destinations to the main table lets the per-/30 fctap routes win.
pub fn build_return_rule_add(vm_subnet: &str, pref: u32) -> Vec<String> {
    vec![
        "rule".into(),
        "add".into(),
        "to".into(),
        vm_subnet.into(),
        "lookup".into(),
        "main".into(),
        "pref".into(),
        pref.to_string(),
    ]
}

pub fn build_return_rule_show(vm_subnet: &str, pref: u32) -> Vec<String> {
    vec![
        "rule".into(),
        "show".into(),
        "to".into(),
        vm_subnet.into(),
        "pref".into(),
        pref.to_string(),
    ]
}

// ---------------------------------------------------------------------------
// Execution wrappers (shell-out via tokio::process::Command)
// ---------------------------------------------------------------------------

/// The service is non-root and holds CAP_NET_ADMIN only as a permitted file
/// capability. Raising it as ambient in the forked child is what lets `ip` and
/// `iptables` use it while firecracker, spawned without this hook, gets none.
fn net_admin_command(program: &str) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(program);
    // SAFETY: the hook makes only capget, capset and prctl syscalls, which are
    // async-signal-safe, and touches no memory shared with the parent.
    unsafe {
        cmd.pre_exec(|| {
            raise_ambient_net_admin();
            Ok(())
        });
    }
    cmd
}

#[cfg(target_os = "linux")]
fn raise_ambient_net_admin() {
    const CAP_NET_ADMIN: u32 = 12;
    const LINUX_CAPABILITY_VERSION_3: u32 = 0x2008_0522;

    #[repr(C)]
    struct Header {
        version: u32,
        pid: libc::c_int,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Data {
        effective: u32,
        permitted: u32,
        inheritable: u32,
    }

    let mut header = Header {
        version: LINUX_CAPABILITY_VERSION_3,
        pid: 0,
    };
    let mut data = [Data {
        effective: 0,
        permitted: 0,
        inheritable: 0,
    }; 2];
    let bit = 1u32 << CAP_NET_ADMIN;
    // SAFETY: header and data match the kernel's v3 layout, two data words.
    unsafe {
        if libc::syscall(libc::SYS_capget, &mut header, data.as_mut_ptr()) != 0
            || data[0].permitted & bit == 0
        {
            return;
        }
        data[0].inheritable |= bit;
        if libc::syscall(libc::SYS_capset, &header, data.as_ptr()) != 0 {
            return;
        }
        libc::prctl(
            libc::PR_CAP_AMBIENT,
            libc::PR_CAP_AMBIENT_RAISE as libc::c_ulong,
            CAP_NET_ADMIN as libc::c_ulong,
            0 as libc::c_ulong,
            0 as libc::c_ulong,
        );
    }
}

#[cfg(not(target_os = "linux"))]
fn raise_ambient_net_admin() {}

/// Run an external command to completion and surface structured errors.
/// Internal helper shared by `run_ip` and `run_iptables`.
async fn run(program: &str, args: &[String]) -> Result<String, TapError> {
    let output = net_admin_command(program)
        .args(args)
        .output()
        .await
        .map_err(|e| TapError::Spawn {
            program: program.to_string(),
            source: e,
        })?;

    if !output.status.success() {
        return Err(TapError::CommandFailed {
            program: program.to_string(),
            args: args.to_vec(),
            exit_code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Run `ip {args...}`.
pub async fn run_ip(args: &[String]) -> Result<String, TapError> {
    run("ip", args).await
}

/// Run `iptables {args...}`.
pub async fn run_iptables(args: &[String]) -> Result<String, TapError> {
    run("iptables", args).await
}

/// Rule-present check: returns Ok(true) if `iptables -C` succeeds,
/// Ok(false) if it exits non-zero (rule not present), or an error if
/// iptables itself failed to execute.
async fn iptables_rule_exists(check_args: &[String]) -> Result<bool, TapError> {
    let output = net_admin_command("iptables")
        .args(check_args)
        .output()
        .await
        .map_err(|e| TapError::Spawn {
            program: "iptables".into(),
            source: e,
        })?;
    Ok(output.status.success())
}

// ---------------------------------------------------------------------------
// TapManager — public surface
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct TapManager {
    config: TapConfig,
}

impl TapManager {
    pub fn new(config: TapConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &TapConfig {
        &self.config
    }

    /// One-time pod-level setup: enable IP forwarding and install
    /// MASQUERADE + FORWARD rules for the VM subnet ↔ tunnel path.
    /// Idempotent — safe to call on every startup.
    pub async fn init(&self) -> Result<(), TapError> {
        // 1. IP forwarding
        run("sysctl", &["-w".into(), "net.ipv4.ip_forward=1".into()]).await?;

        // 2. NAT MASQUERADE (add only if not already present)
        if !iptables_rule_exists(&build_nat_masquerade_check(
            &self.config.vm_subnet,
            &self.config.tunnel_iface,
        ))
        .await?
        {
            run_iptables(&build_nat_masquerade(
                &self.config.vm_subnet,
                &self.config.tunnel_iface,
            ))
            .await?;
        }

        // 3. FORWARD: VM → tunnel
        if !iptables_rule_exists(&build_forward_out_check(
            &self.config.vm_subnet,
            &self.config.tunnel_iface,
        ))
        .await?
        {
            run_iptables(&build_forward_out(
                &self.config.vm_subnet,
                &self.config.tunnel_iface,
            ))
            .await?;
        }

        // 4. FORWARD: tunnel → VM (reply traffic only)
        if !iptables_rule_exists(&build_forward_return_check(
            &self.config.vm_subnet,
            &self.config.tunnel_iface,
        ))
        .await?
        {
            run_iptables(&build_forward_return(
                &self.config.vm_subnet,
                &self.config.tunnel_iface,
            ))
            .await?;
        }

        let subnet = &self.config.vm_subnet;
        for destination in PRIVATE_DESTINATIONS {
            if !iptables_rule_exists(&build_forward_reject_private_check(subnet, destination))
                .await?
            {
                run_iptables(&build_forward_reject_private(subnet, destination)).await?;
            }
        }

        if iptables_rule_exists(&build_input_accept_legacy_check(subnet)).await? {
            run_iptables(&build_input_accept_legacy_delete(subnet)).await?;
        }
        if !iptables_rule_exists(&build_input_reject_new_check(subnet)).await? {
            run_iptables(&build_input_reject_new(subnet)).await?;
        }
        if !iptables_rule_exists(&build_input_replies_check(subnet)).await? {
            run_iptables(&build_input_replies(subnet)).await?;
        }

        if !iptables_rule_exists(&build_output_accept_check(&self.config.vm_subnet)).await? {
            run_iptables(&build_output_accept(&self.config.vm_subnet)).await?;
        }

        // ip rule that beats Gluetun's `from all to 172.16/12 lookup 199`
        // (pref 99) so reply traffic to the VM subnet ends up in the main
        // table where the per-/30 fctap routes live.
        let show = run_ip(&build_return_rule_show(
            &self.config.vm_subnet,
            VM_RETURN_RULE_PREF,
        ))
        .await
        .unwrap_or_default();
        if show.trim().is_empty() {
            run_ip(&build_return_rule_add(
                &self.config.vm_subnet,
                VM_RETURN_RULE_PREF,
            ))
            .await?;
        }

        Ok(())
    }

    /// Create a TAP device for the given IP allocation, assign the
    /// host-side IP, and bring the interface up.
    pub async fn create_tap(&self, allocation: &IpAllocation) -> Result<TapDevice, TapError> {
        let name = tap_name(allocation.slot_index())?;

        run_ip(&build_tap_create(&name, self.config.jailer_uid)).await?;
        run_ip(&build_addr_add(
            &name,
            allocation.host_ip,
            allocation.prefix_len,
        ))
        .await?;
        run_ip(&build_link_up(&name)).await?;

        Ok(TapDevice {
            name,
            host_ip: allocation.host_ip,
            guest_ip: allocation.guest_ip,
            prefix_len: allocation.prefix_len,
        })
    }

    /// Delete a TAP device. Swallows "does not exist" errors so cleanup
    /// paths can be called without pre-checking.
    pub async fn destroy_tap(&self, tap: &TapDevice) -> Result<(), TapError> {
        match run_ip(&build_link_del(&tap.name)).await {
            Ok(_) => Ok(()),
            Err(TapError::CommandFailed { stderr, .. })
                if stderr.contains("Cannot find device") || stderr.contains("does not exist") =>
            {
                Ok(())
            }
            Err(e) => Err(e),
        }
    }
}

// ---------------------------------------------------------------------------
// Tests — command-builder helpers only (no shell-out)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistent::Ipv4Pool;

    #[test]
    fn tap_error_display_and_source() {
        let spawn = TapError::Spawn {
            program: "ip".into(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "no such file"),
        };
        assert_eq!(spawn.to_string(), "failed to spawn ip: no such file");
        assert!(std::error::Error::source(&spawn).is_some());

        let failed = TapError::CommandFailed {
            program: "iptables".into(),
            args: vec!["-I".into(), "INPUT".into()],
            exit_code: Some(2),
            stderr: "  permission denied\n".into(),
        };
        assert_eq!(
            failed.to_string(),
            r#"iptables ["-I", "INPUT"] exited with 2: permission denied"#
        );
        assert!(std::error::Error::source(&failed).is_none());

        // Killed by a signal: no exit code to report.
        let signalled = TapError::CommandFailed {
            program: "ip".into(),
            args: vec![],
            exit_code: None,
            stderr: String::new(),
        };
        assert!(signalled.to_string().contains("exited with ?"));

        let too_long = TapError::NameTooLong("fctap-4294967295".into());
        assert_eq!(
            too_long.to_string(),
            r#"TAP name "fctap-4294967295" exceeds IFNAMSIZ (15)"#
        );
        assert!(std::error::Error::source(&too_long).is_none());
    }

    /// The three env vars are read once each; unset falls back to the
    /// deployment defaults. Serialised because it mutates process env.
    #[test]
    #[serial_test::serial]
    fn tap_config_from_env_reads_overrides_and_defaults() {
        for k in ["FC_JAILER_UID", "FC_TUNNEL_IFACE", "FC_PERSISTENT_SUBNET"] {
            unsafe { std::env::remove_var(k) };
        }
        let defaults = TapConfig::from_env();
        assert_eq!(defaults.jailer_uid, 10001);
        assert_eq!(defaults.tunnel_iface, "wg0");
        assert_eq!(defaults.vm_subnet, "172.18.0.0/16");

        unsafe {
            std::env::set_var("FC_JAILER_UID", "12345");
            std::env::set_var("FC_TUNNEL_IFACE", "eth1");
            std::env::set_var("FC_PERSISTENT_SUBNET", "10.9.0.0/20");
        }
        let overridden = TapConfig::from_env();
        assert_eq!(overridden.jailer_uid, 12345);
        assert_eq!(overridden.tunnel_iface, "eth1");
        assert_eq!(overridden.vm_subnet, "10.9.0.0/20");

        // An unparseable uid falls back rather than panicking.
        unsafe { std::env::set_var("FC_JAILER_UID", "not-a-number") };
        assert_eq!(TapConfig::from_env().jailer_uid, 10001);

        for k in ["FC_JAILER_UID", "FC_TUNNEL_IFACE", "FC_PERSISTENT_SUBNET"] {
            unsafe { std::env::remove_var(k) };
        }
    }

    #[test]
    fn tap_manager_exposes_its_config() {
        let cfg = TapConfig {
            jailer_uid: 7,
            tunnel_iface: "wg0".into(),
            vm_subnet: "172.18.0.0/16".into(),
        };
        let mgr = TapManager::new(cfg.clone());
        assert_eq!(mgr.config().jailer_uid, cfg.jailer_uid);
        assert_eq!(mgr.config().tunnel_iface, cfg.tunnel_iface);
        assert_eq!(mgr.config().vm_subnet, cfg.vm_subnet);
    }

    /// `run` has two failure shapes and they are reported differently: a
    /// program that is not on PATH never starts (Spawn, carrying the io
    /// error as its source), and a program that starts and exits non-zero
    /// carries its code and stderr (CommandFailed).
    #[tokio::test]
    async fn run_distinguishes_spawn_failure_from_command_failure() {
        let spawn_err = run("fc-no-such-program-ac41", &[]).await.unwrap_err();
        assert!(
            matches!(&spawn_err, TapError::Spawn { program, .. } if program == "fc-no-such-program-ac41"),
            "got {spawn_err:?}"
        );

        let failed = run("/bin/sh", &["-c".into(), "echo boom >&2; exit 3".into()])
            .await
            .unwrap_err();
        match failed {
            TapError::CommandFailed {
                exit_code, stderr, ..
            } => {
                assert_eq!(exit_code, Some(3));
                assert_eq!(stderr.trim(), "boom");
            }
            other => panic!("expected CommandFailed, got {other:?}"),
        }

        let out = run("/bin/sh", &["-c".into(), "echo hello".into()])
            .await
            .unwrap();
        assert_eq!(out.trim(), "hello");
    }

    /// `run_ip` and `run_iptables` are the only callers that name the
    /// program, so the binding is what is worth asserting.
    #[tokio::test]
    async fn run_ip_and_run_iptables_name_their_program() {
        let ip_err = run_ip(&["fc-not-a-subcommand".into()]).await.unwrap_err();
        let iptables_err = run_iptables(&["--fc-not-a-flag".into()]).await.unwrap_err();
        for (err, want) in [(ip_err, "ip"), (iptables_err, "iptables")] {
            let named = match &err {
                TapError::Spawn { program, .. } => program.clone(),
                TapError::CommandFailed { program, .. } => program.clone(),
                other => panic!("unexpected {other:?}"),
            };
            assert_eq!(named, want);
        }
    }

    #[test]
    fn input_admits_only_replies_from_guests() {
        let replies = build_input_replies("172.18.0.0/16");
        assert_eq!(
            replies,
            vec![
                "-I",
                "INPUT",
                "-s",
                "172.18.0.0/16",
                "-m",
                "state",
                "--state",
                "ESTABLISHED,RELATED",
                "-j",
                "ACCEPT",
            ]
        );
        let reject = build_input_reject_new("172.18.0.0/16");
        assert_eq!(
            reject,
            vec![
                "-I",
                "INPUT",
                "-s",
                "172.18.0.0/16",
                "-m",
                "state",
                "!",
                "--state",
                "ESTABLISHED,RELATED",
                "-j",
                "REJECT",
                "--reject-with",
                "icmp-port-unreachable",
            ]
        );
        for (check, insert) in [
            (build_input_replies_check("172.18.0.0/16"), replies),
            (build_input_reject_new_check("172.18.0.0/16"), reject),
        ] {
            assert_eq!(check[0], "-C");
            assert_eq!(check[1..], insert[1..]);
        }
    }

    #[test]
    fn legacy_input_accept_is_the_broad_rule_earlier_releases_installed() {
        assert_eq!(
            build_input_accept_legacy_delete("172.18.0.0/16"),
            vec!["-D", "INPUT", "-s", "172.18.0.0/16", "-j", "ACCEPT"]
        );
        assert_eq!(
            build_input_accept_legacy_check("172.18.0.0/16"),
            vec!["-C", "INPUT", "-s", "172.18.0.0/16", "-j", "ACCEPT"]
        );
    }

    #[test]
    fn output_accept_is_an_insert_and_check_pair() {
        // OUTPUT matches on destination, INPUT on source -- getting these the
        // same way round is what leaves endpoints stuck in Starting.
        assert_eq!(
            build_output_accept("172.18.0.0/16"),
            vec!["-I", "OUTPUT", "-d", "172.18.0.0/16", "-j", "ACCEPT"]
        );
        assert_eq!(
            build_output_accept_check("172.18.0.0/16"),
            vec!["-C", "OUTPUT", "-d", "172.18.0.0/16", "-j", "ACCEPT"]
        );
    }

    #[test]
    fn private_fence_rejects_each_range_and_checks_the_same_rule() {
        for destination in PRIVATE_DESTINATIONS {
            let insert = build_forward_reject_private("172.18.0.0/16", destination);
            assert_eq!(
                insert,
                vec![
                    "-I",
                    "FORWARD",
                    "-s",
                    "172.18.0.0/16",
                    "-d",
                    destination,
                    "-j",
                    "REJECT",
                    "--reject-with",
                    "icmp-net-unreachable",
                ]
            );
            let check = build_forward_reject_private_check("172.18.0.0/16", destination);
            assert_eq!(check[0], "-C");
            assert_eq!(check[1..], insert[1..]);
        }
    }

    #[test]
    fn private_fence_covers_the_vm_pool_so_guests_are_kept_apart() {
        assert!(PRIVATE_DESTINATIONS.contains(&"172.16.0.0/12"));
    }

    #[test]
    fn private_fence_is_inserted_ahead_of_the_appended_accepts() {
        assert_eq!(
            build_forward_reject_private("172.18.0.0/16", "10.0.0.0/8")[0],
            "-I"
        );
        assert_eq!(build_forward_out("172.18.0.0/16", "eth0")[0], "-A");
        assert_eq!(build_forward_return("172.18.0.0/16", "eth0")[0], "-A");
    }

    #[test]
    fn tap_name_fits_ifnamsiz() {
        assert_eq!(tap_name(0).unwrap(), "fctap-0");
        assert_eq!(tap_name(42).unwrap(), "fctap-42");
        // Max slot index in a /16 pool = 16383 (5 digits) → 11 chars — fits.
        assert_eq!(tap_name(16383).unwrap(), "fctap-16383");
    }

    #[test]
    fn tap_name_rejects_overflow() {
        // Forged 10-digit index to exceed the 15-char limit.
        let huge = u32::MAX;
        let name = format!("{TAP_PREFIX}{huge}");
        assert!(name.len() > IFNAMSIZ_LIMIT);
        assert!(matches!(tap_name(huge), Err(TapError::NameTooLong(_))));
    }

    #[test]
    fn build_tap_create_matches_iproute2() {
        let args = build_tap_create("fctap-7", 10001);
        assert_eq!(
            args,
            vec![
                "tuntap", "add", "dev", "fctap-7", "mode", "tap", "user", "10001"
            ]
        );
    }

    #[test]
    fn build_addr_add_includes_cidr() {
        let args = build_addr_add("fctap-7", Ipv4Addr::new(172, 18, 0, 29), 30);
        assert_eq!(
            args,
            vec!["addr", "add", "172.18.0.29/30", "dev", "fctap-7"]
        );
    }

    #[test]
    fn build_link_up_is_simple() {
        assert_eq!(
            build_link_up("fctap-7"),
            vec!["link", "set", "dev", "fctap-7", "up"]
        );
    }

    #[test]
    fn build_link_del_is_simple() {
        assert_eq!(
            build_link_del("fctap-7"),
            vec!["link", "del", "dev", "fctap-7"]
        );
    }

    #[test]
    fn masquerade_rule_is_pool_scoped() {
        let args = build_nat_masquerade("172.18.0.0/16", "wg0");
        assert_eq!(
            args,
            vec![
                "-t",
                "nat",
                "-A",
                "POSTROUTING",
                "-s",
                "172.18.0.0/16",
                "-o",
                "wg0",
                "-j",
                "MASQUERADE",
            ]
        );
    }

    #[test]
    fn masquerade_check_swaps_add_for_check() {
        let add = build_nat_masquerade("172.18.0.0/16", "wg0");
        let check = build_nat_masquerade_check("172.18.0.0/16", "wg0");
        assert!(add.contains(&"-A".to_string()));
        assert!(check.contains(&"-C".to_string()));
        assert!(!check.contains(&"-A".to_string()));
        // Everything else is identical
        let stripped = |v: Vec<String>| -> Vec<String> {
            v.into_iter().filter(|s| s != "-A" && s != "-C").collect()
        };
        assert_eq!(stripped(add), stripped(check));
    }

    #[test]
    fn forward_out_rule_matches_subnet_and_iface() {
        assert_eq!(
            build_forward_out("172.18.0.0/16", "wg0"),
            vec![
                "-A",
                "FORWARD",
                "-s",
                "172.18.0.0/16",
                "-o",
                "wg0",
                "-j",
                "ACCEPT",
            ]
        );
    }

    #[test]
    fn forward_return_limits_to_established_related() {
        let args = build_forward_return("172.18.0.0/16", "wg0");
        assert!(args.contains(&"ESTABLISHED,RELATED".to_string()));
        assert!(args.contains(&"-i".to_string()));
        assert!(args.contains(&"-d".to_string()));
    }

    #[test]
    fn forward_checks_all_swap_add_for_check() {
        let out_check = build_forward_out_check("10.0.0.0/16", "tun0");
        let ret_check = build_forward_return_check("10.0.0.0/16", "tun0");
        assert!(out_check.contains(&"-C".to_string()));
        assert!(ret_check.contains(&"-C".to_string()));
        assert!(!out_check.contains(&"-A".to_string()));
        assert!(!ret_check.contains(&"-A".to_string()));
    }

    /// Unset env falls back to the deployment defaults.
    #[test]
    #[serial_test::serial]
    fn config_from_env_uses_defaults_when_unset() {
        unsafe {
            std::env::remove_var("FC_JAILER_UID");
            std::env::remove_var("FC_TUNNEL_IFACE");
            std::env::remove_var("FC_PERSISTENT_SUBNET");
        }
        let cfg = TapConfig::from_env();
        assert_eq!(cfg.jailer_uid, 10001);
        assert_eq!(cfg.tunnel_iface, "wg0");
        assert_eq!(cfg.vm_subnet, "172.18.0.0/16");
    }

    #[test]
    fn allocation_to_tap_name_is_stable() {
        let pool = Ipv4Pool::new(Ipv4Addr::new(172, 18, 0, 0), 16).unwrap();
        let a = pool.allocate().unwrap();
        let b = pool.allocate().unwrap();
        assert_eq!(tap_name(a.slot_index()).unwrap(), "fctap-0");
        assert_eq!(tap_name(b.slot_index()).unwrap(), "fctap-1");
    }

    #[test]
    fn return_rule_add_targets_main_with_higher_priority_than_gluetun() {
        let args = build_return_rule_add("172.18.0.0/16", VM_RETURN_RULE_PREF);
        assert_eq!(
            args,
            vec![
                "rule",
                "add",
                "to",
                "172.18.0.0/16",
                "lookup",
                "main",
                "pref",
                "50"
            ]
        );
        assert!(VM_RETURN_RULE_PREF < 99, "must beat Gluetun's pref 99");
    }

    #[test]
    fn return_rule_show_uses_same_selector() {
        let args = build_return_rule_show("172.18.0.0/16", VM_RETURN_RULE_PREF);
        assert_eq!(
            args,
            vec!["rule", "show", "to", "172.18.0.0/16", "pref", "50"]
        );
    }
}
