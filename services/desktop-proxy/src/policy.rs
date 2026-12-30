#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    View,
    Manage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    KasmProxy,
    KasmLaunch,
    KasmLaunchUrl,
    KasmScale,
    KasmWorkspaces,
    Vnc,
    VncInfo,
    VncControl,
    VncSessions,
    Guac,
}

impl Route {
    pub fn need(self) -> Need {
        match self {
            // Scaling changes the cluster, as a VM start does on dashboard-proxy.
            Route::KasmScale | Route::Guac => Need::Manage,
            _ => Need::View,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Route::KasmProxy => "kasm",
            Route::KasmLaunch => "kasm-launch",
            Route::KasmLaunchUrl => "kasm-launch-url",
            Route::KasmScale => "kasm-scale",
            Route::KasmWorkspaces => "kasm-workspaces",
            Route::Vnc => "vnc",
            Route::VncInfo => "vnc-info",
            Route::VncControl => "vnc-control",
            Route::VncSessions => "vnc-sessions",
            Route::Guac => "guac",
        }
    }

    /// The browser-opened route `path` lies on, the only kind a ticket is for:
    /// a browser sets no header on a socket, iframe or navigation.
    pub fn ticketed(path: &str) -> Option<Route> {
        const PREFIXES: [(&str, Route); 7] = [
            ("/dashboard/kasm/launch", Route::KasmLaunch),
            ("/dashboard/kasm/proxy", Route::KasmProxy),
            ("/dashboard/vm/vnc", Route::Vnc),
            ("/dashboard/vm/vnc-info", Route::VncInfo),
            ("/dashboard/vm/vnc-control", Route::VncControl),
            ("/dashboard/vm/vnc-sessions", Route::VncSessions),
            ("/dashboard/guac/proxy", Route::Guac),
        ];
        if path.len() > MAX_TICKET_PATH || !clean(path.strip_prefix('/')?) {
            return None;
        }
        PREFIXES
            .iter()
            .find(|(prefix, _)| under(path, prefix))
            .map(|(_, route)| *route)
    }
}

const MAX_TICKET_PATH: usize = 512;

/// `path` is `prefix` or below it, on a segment boundary.
pub fn under(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix)
        .is_some_and(|t| t.is_empty() || t.starts_with('/'))
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// `rest` is the raw path after `/proxy/`; anything an upstream could
/// normalise into another path is refused.
pub fn clean(rest: &str) -> bool {
    if rest.contains("//") || rest.contains('\\') {
        return false;
    }
    if rest.split('/').any(|seg| seg == "." || seg == "..") {
        return false;
    }
    let lower = rest.to_ascii_lowercase();
    !["%2e", "%2f", "%5c"].iter().any(|enc| lower.contains(enc))
}

/// The query an upstream may see: the caller's own credentials taken out.
pub fn without_credentials(query: Option<&str>) -> Option<String> {
    let kept: Vec<&str> = query?
        .split('&')
        .filter(|kv| {
            url::form_urlencoded::parse(kv.as_bytes())
                .next()
                .is_some_and(|(k, _)| k != "access_token" && k != "ticket")
        })
        .collect();
    (!kept.is_empty()).then(|| kept.join("&"))
}

pub fn query_param(query: Option<&str>, key: &str) -> Option<String> {
    url::form_urlencoded::parse(query?.as_bytes())
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

pub const MAX_LAUNCH_URL: usize = 2048;

fn ipv4_blocked(ip: &std::net::Ipv4Addr) -> bool {
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
}

/// What the Kasm browser may be sent to: a public http(s) page.
pub fn launch_target(raw: &str) -> Result<(), &'static str> {
    if raw.is_empty() || raw.len() > MAX_LAUNCH_URL {
        return Err("invalid url length");
    }
    let parsed = url::Url::parse(raw).map_err(|_| "url parse failed")?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("scheme not allowed");
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("embedded credentials rejected");
    }
    match parsed.host().ok_or("host required")? {
        url::Host::Domain(d) => {
            let d = d.to_ascii_lowercase();
            if d == "localhost"
                || [".localhost", ".internal", ".cluster.local", ".svc"]
                    .iter()
                    .any(|s| d.ends_with(s))
            {
                return Err("host not allowed");
            }
        }
        url::Host::Ipv4(ip) => {
            if ipv4_blocked(&ip) {
                return Err("ipv4 host not allowed");
            }
        }
        url::Host::Ipv6(ip) => {
            // ::ffff:169.254.169.254 must meet the IPv4 rules.
            if let Some(v4) = ip.to_ipv4_mapped().or_else(|| ip.to_ipv4())
                && ipv4_blocked(&v4)
            {
                return Err("ipv6-mapped ipv4 host not allowed");
            }
            if ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || (ip.segments()[0] & 0xfe00) == 0xfc00
            {
                return Err("ipv6 host not allowed");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_to_the_cluster_need_manage() {
        assert_eq!(Route::KasmScale.need(), Need::Manage);
        assert_eq!(Route::Guac.need(), Need::Manage);
        for r in [
            Route::KasmProxy,
            Route::KasmLaunch,
            Route::KasmLaunchUrl,
            Route::KasmWorkspaces,
            Route::Vnc,
            Route::VncInfo,
            Route::VncControl,
            Route::VncSessions,
        ] {
            assert_eq!(r.need(), Need::View, "{r:?}");
        }
    }

    #[test]
    fn tickets_only_for_routes_a_browser_opens() {
        for (path, want) in [
            ("/dashboard/kasm/launch", Some(Route::KasmLaunch)),
            ("/dashboard/kasm/proxy/", Some(Route::KasmProxy)),
            ("/dashboard/vm/vnc/windows-builder", Some(Route::Vnc)),
            (
                "/dashboard/vm/vnc-info/windows-builder",
                Some(Route::VncInfo),
            ),
            (
                "/dashboard/vm/vnc-control/windows-builder",
                Some(Route::VncControl),
            ),
            ("/dashboard/vm/vnc-sessions", Some(Route::VncSessions)),
            (
                "/dashboard/guac/proxy/guacamole/websocket-tunnel",
                Some(Route::Guac),
            ),
            ("/dashboard/kasm/scale/kasm-vpn", None),
            ("/dashboard/kasm/workspaces", None),
            ("/dashboard/vm/vncx", None),
            ("/dashboard/kasm/proxy/../scale/kasm-vpn", None),
            ("/dashboard/kasm/proxy/%2e%2e", None),
            ("dashboard/kasm/launch", None),
            ("", None),
        ] {
            assert_eq!(Route::ticketed(path), want, "{path}");
        }
        let long = format!("/dashboard/kasm/proxy/{}", "x".repeat(MAX_TICKET_PATH));
        assert_eq!(Route::ticketed(&long), None);
    }

    #[test]
    fn under_is_on_a_segment_boundary() {
        assert!(under("/a/b", "/a/b"));
        assert!(under("/a/b/c", "/a/b"));
        assert!(!under("/a/bc", "/a/b"));
        assert!(!under("/a", "/a/b"));
    }

    #[test]
    fn names_are_kubernetes_names() {
        assert!(valid_name("windows-builder"));
        assert!(!valid_name(""));
        assert!(!valid_name("a/b"));
        assert!(!valid_name("a.b"));
        assert!(!valid_name(".."));
        assert!(!valid_name(&"a".repeat(64)));
    }

    #[test]
    fn clean_refuses_walks() {
        assert!(clean("vnc.html"));
        assert!(clean("app/ui.js"));
        assert!(clean(""));
        assert!(!clean("a/../b"));
        assert!(!clean("a//b"));
        assert!(!clean("%2e%2e/x"));
        assert!(!clean("a%2Fb"));
        assert!(!clean("a\\b"));
    }

    #[test]
    fn credentials_never_leave_in_the_query() {
        assert_eq!(without_credentials(None), None);
        assert_eq!(without_credentials(Some("access_token=t")), None);
        assert_eq!(
            without_credentials(Some("a=1&access_token=t&b=2")).as_deref(),
            Some("a=1&b=2")
        );
        assert_eq!(
            without_credentials(Some("access_token_x=1&tickets=2")).as_deref(),
            Some("access_token_x=1&tickets=2")
        );
        for cred in ["ticket=t", "ticket", "%74icket=t", "access%5Ftoken=t"] {
            assert_eq!(without_credentials(Some(cred)), None, "{cred}");
            let q = format!("a=%20&{cred}");
            assert_eq!(without_credentials(Some(&q)).as_deref(), Some("a=%20"));
        }
        assert_eq!(
            query_param(Some("access_token=t&viewer_id=a%20b"), "viewer_id").as_deref(),
            Some("a b")
        );
    }

    #[test]
    fn launch_target_allows_public_pages() {
        assert!(launch_target("https://example.com/").is_ok());
        assert!(launch_target("https://docs.kbve.com/foo?a=1").is_ok());
        assert!(launch_target("http://93.184.216.34/").is_ok());
    }

    #[test]
    fn launch_target_refuses_the_inside() {
        for bad in [
            "http://localhost/",
            "http://api.localhost/",
            "http://argo.argocd.svc/",
            "http://foo.cluster.local/",
            "http://bar.internal/",
            "http://10.0.0.1/",
            "http://192.168.1.1/",
            "http://127.0.0.1/",
            "http://169.254.169.254/",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:169.254.169.254]/",
            "http://[::ffff:10.0.0.1]/",
            "http://[fd00::1]/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://user:pass@example.com/",
            "",
        ] {
            assert!(launch_target(bad).is_err(), "{bad}");
        }
        let long = format!("https://example.com/{}", "x".repeat(MAX_LAUNCH_URL));
        assert_eq!(launch_target(&long), Err("invalid url length"));
    }
}
