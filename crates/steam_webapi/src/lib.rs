//! Steam's partner Web API, server to server with the publisher key: the
//! client holds a ticket and nothing that could vouch for itself.

use std::ops::RangeInclusive;
use std::time::Duration;

pub const PARTNER: &str = "https://partner.steam-api.com";

/// Each call: a slow Steam costs a caller its answer after this long.
const TIMEOUT: Duration = Duration::from_secs(3);

/// `GetAuthTicketForWebApi` fills at most 2560 bytes.
pub const TICKET_HEX: RangeInclusive<usize> = 16..=5120;

#[derive(Clone)]
pub struct WebApi {
    key: String,
    identity: String,
    apps: Vec<u32>,
    base: String,
    client: reqwest::Client,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    App,
    Ticket,
    Banned,
    /// Not a row Steam holds for anyone.
    Item,
    Unreadable,
    Steam(String),
}

#[derive(Debug)]
pub enum Unusable {
    Key,
    Identity,
    Client(reqwest::Error),
}

impl WebApi {
    /// `identity` is the string the client passed to `GetAuthTicketForWebApi`;
    /// a ticket minted for another service is refused by Steam.
    pub fn new(
        key: String,
        identity: String,
        apps: Vec<u32>,
        base: String,
    ) -> Result<Self, Unusable> {
        if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Err(Unusable::Key);
        }
        if identity.is_empty()
            || !identity
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        {
            return Err(Unusable::Identity);
        }
        let client = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .build()
            .map_err(Unusable::Client)?;
        Ok(Self {
            key,
            identity,
            apps,
            base,
            client,
        })
    }

    pub fn serves(&self, app: u32) -> bool {
        self.apps.contains(&app)
    }

    pub async fn authenticate(&self, ticket: &str, app: u32) -> Result<u64, Refusal> {
        if !self.serves(app) {
            return Err(Refusal::App);
        }
        if !is_ticket(ticket) {
            return Err(Refusal::Ticket);
        }

        verdict(
            &self
                .get(
                    "/ISteamUserAuth/AuthenticateUserTicket/v1/",
                    &self.ticket_query(ticket, app),
                )
                .await?,
        )
    }

    /// Steam refuses a ticket asked about under any identity but its own.
    fn ticket_query(&self, ticket: &str, app: u32) -> String {
        format!("appid={app}&ticket={ticket}&identity={}", self.identity)
    }

    /// The persona name as Steam holds it, unsanitized.
    pub async fn persona(&self, steamid: u64) -> Result<Option<String>, Refusal> {
        let body = self
            .get(
                "/ISteamUser/GetPlayerSummaries/v2/",
                &format!("steamids={steamid}"),
            )
            .await?;
        Ok(persona_in(&body, steamid))
    }

    /// The URL carries the key and the ticket, so it never reaches a log.
    pub async fn get(&self, path: &str, query: &str) -> Result<Vec<u8>, Refusal> {
        let url = format!("{}{path}?key={}&{query}", self.base, self.key);
        let scrub = |error: reqwest::Error| Refusal::Steam(error.without_url().to_string());
        let response = self.client.get(url).send().await.map_err(scrub)?;
        if !response.status().is_success() {
            return Err(Refusal::Steam(response.status().to_string()));
        }
        Ok(response.bytes().await.map_err(scrub)?.to_vec())
    }

    /// The key goes in the body, as Steam asks of a call that changes
    /// something; it is kept from a log the same way.
    pub async fn post(&self, path: &str, form: &str) -> Result<Vec<u8>, Refusal> {
        let url = format!("{}{path}", self.base);
        let scrub = |error: reqwest::Error| Refusal::Steam(error.without_url().to_string());
        let response = self
            .client
            .post(url)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(format!("key={}&{form}", self.key))
            .send()
            .await
            .map_err(scrub)?;
        if !response.status().is_success() {
            return Err(Refusal::Steam(response.status().to_string()));
        }
        Ok(response.bytes().await.map_err(scrub)?.to_vec())
    }
}

/// Also what keeps the ticket from writing anything else into the query.
fn is_ticket(ticket: &str) -> bool {
    TICKET_HEX.contains(&ticket.len())
        && ticket.len().is_multiple_of(2)
        && ticket.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn verdict(body: &[u8]) -> Result<u64, Refusal> {
    let body: serde_json::Value = serde_json::from_slice(body).map_err(|_| Refusal::Unreadable)?;
    let response = &body["response"];
    if let Some(error) = response.get("error") {
        return Err(Refusal::Steam(
            error["errordesc"].as_str().unwrap_or("").to_string(),
        ));
    }

    let params = &response["params"];
    if params["result"].as_str() != Some("OK") {
        return Err(Refusal::Ticket);
    }
    if params["publisherbanned"].as_bool() == Some(true) {
        return Err(Refusal::Banned);
    }
    params["steamid"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .ok_or(Refusal::Unreadable)
}

fn persona_in(body: &[u8], steamid: u64) -> Option<String> {
    let body: serde_json::Value = serde_json::from_slice(body).ok()?;
    let wanted = steamid.to_string();
    let player = body["response"]["players"]
        .as_array()?
        .iter()
        .find(|player| player["steamid"].as_str() == Some(wanted.as_str()))?;
    Some(player["personaname"].as_str()?.to_string())
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use super::*;

    const KEY: &str = "0123456789ABCDEF";
    const APP: u32 = 2_238_370;
    const TICKET: &str = "00112233445566778899aabbccddeeff";
    const OK: &str = r#"{"response":{"params":{"result":"OK","steamid":"76561197960287930","ownersteamid":"76561197960287930","vacbanned":false,"publisherbanned":false}}}"#;
    const INVALID: &str =
        r#"{"response":{"error":{"errorcode":101,"errordesc":"Invalid ticket"}}}"#;

    fn api(identity: &str, base: &str) -> WebApi {
        WebApi::new(
            KEY.to_string(),
            identity.to_string(),
            vec![APP],
            base.to_string(),
        )
        .expect("a client")
    }

    /// Steam as far as one ticket: vouched for only under the identity it was
    /// minted for. Answers `asks` requests, then ends.
    fn steam_holding(minted_for: &'static str, asks: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let base = format!("http://{}", listener.local_addr().expect("an address"));
        std::thread::spawn(move || {
            for stream in listener.incoming().take(asks) {
                let mut stream = stream.expect("a caller");
                let mut request = String::new();
                BufReader::new(&stream)
                    .read_line(&mut request)
                    .expect("a request line");
                let identity = request
                    .split([' ', '?', '&'])
                    .find_map(|part| part.strip_prefix("identity="));
                let body = if identity == Some(minted_for) {
                    OK
                } else {
                    INVALID
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
                .expect("an answer");
            }
        });
        base
    }

    /// Port 9 on loopback refuses at once.
    fn unreachable() -> WebApi {
        api("rareicon", "http://127.0.0.1:9")
    }

    #[test]
    fn a_ticket_is_asked_about_under_the_callers_own_identity() {
        let door = api("rareicon", PARTNER).ticket_query(TICKET, APP);
        let bridge = api("kbve-steam-oidc", PARTNER).ticket_query(TICKET, APP);

        assert!(door.ends_with("&identity=rareicon"));
        assert!(bridge.ends_with("&identity=kbve-steam-oidc"));
    }

    #[tokio::test]
    async fn a_ticket_for_another_identity_is_refused() {
        let steam = steam_holding("rareicon", 2);

        assert_eq!(
            api("rareicon", &steam).authenticate(TICKET, APP).await,
            Ok(76_561_197_960_287_930)
        );
        assert_eq!(
            api("kbve-steam-oidc", &steam)
                .authenticate(TICKET, APP)
                .await,
            Err(Refusal::Steam("Invalid ticket".to_string()))
        );
    }

    #[test]
    fn a_key_or_identity_that_would_write_into_the_query_is_unusable() {
        let new = |key: &str, identity: &str| {
            WebApi::new(
                key.to_string(),
                identity.to_string(),
                vec![APP],
                PARTNER.to_string(),
            )
        };

        assert!(matches!(new("KEY&x=1", "rareicon"), Err(Unusable::Key)));
        assert!(matches!(new(KEY, "rareicon&x=1"), Err(Unusable::Identity)));
        assert!(matches!(new(KEY, ""), Err(Unusable::Identity)));
        assert!(new(KEY, "kbve-steam-oidc").is_ok());
    }

    #[test]
    fn an_ok_ticket_names_its_steamid() {
        assert_eq!(verdict(OK.as_bytes()), Ok(76_561_197_960_287_930));
    }

    #[test]
    fn an_error_is_a_refusal() {
        assert_eq!(
            verdict(INVALID.as_bytes()),
            Err(Refusal::Steam("Invalid ticket".to_string()))
        );
    }

    #[test]
    fn a_publisher_ban_is_a_refusal() {
        let body = OK.replace(r#""publisherbanned":false"#, r#""publisherbanned":true"#);

        assert_eq!(verdict(body.as_bytes()), Err(Refusal::Banned));
    }

    #[test]
    fn a_result_that_is_not_ok_is_a_refusal() {
        let body = OK.replace(r#""result":"OK""#, r#""result":"Invalid""#);

        assert_eq!(verdict(body.as_bytes()), Err(Refusal::Ticket));
        assert_eq!(verdict(b"<html>"), Err(Refusal::Unreadable));
    }

    #[tokio::test]
    async fn an_app_not_listed_is_refused_before_steam_is_asked() {
        assert_eq!(
            unreachable().authenticate(TICKET, 480).await,
            Err(Refusal::App)
        );
    }

    #[tokio::test]
    async fn a_ticket_that_is_not_hex_never_reaches_the_query() {
        assert_eq!(
            unreachable()
                .authenticate("00112233445566778899aabbccddee&x=", APP)
                .await,
            Err(Refusal::Ticket)
        );
    }

    #[tokio::test]
    async fn an_unreachable_steam_says_nothing_of_the_key_or_ticket() {
        let Err(Refusal::Steam(error)) = unreachable().authenticate(TICKET, APP).await else {
            panic!("an unreachable steam vouched for somebody");
        };
        assert!(!error.contains(TICKET));
        assert!(!error.contains(KEY));
    }

    #[test]
    fn a_persona_is_read_for_its_own_steamid() {
        let body = r#"{"response":{"players":[{"steamid":"1","personaname":"other"},{"steamid":"76561197960287930","personaname":"gabe"}]}}"#;

        assert_eq!(
            persona_in(body.as_bytes(), 76_561_197_960_287_930).as_deref(),
            Some("gabe")
        );
        assert_eq!(persona_in(body.as_bytes(), 2), None);
    }
}
