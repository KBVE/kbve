use serde::{Deserialize, Serialize, de::DeserializeOwned};

use jedi::supabase::{SupabaseClient, SupabaseConfig};

/// The cooldown, the daily cap, ownership and every listing rule are
/// enforced by the `discordsh.service_*` functions; this only says who is
/// asking.
pub struct Ballot {
    client: SupabaseClient,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct Outcome {
    pub success: bool,
    pub vote_id: Option<String>,
    pub message: String,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct ServerOutcome {
    pub success: bool,
    pub server_id: Option<String>,
    pub message: String,
}

/// A listing as its owner sees it. The columns are named so that `owner_id`
/// and anything added later stay out of a response until chosen.
const MY_LISTING_COLUMNS: &str = "listing_id,kind,slug,name,summary,description,icon_url,banner_url,\
     categories,tags,language,vote_count,status,verified_at,created_at,\
     servers(invite_code,invite_failures),listing_vote_months(month,votes)";

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct MonthVotes {
    pub month: String,
    pub votes: i64,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct MyListing {
    pub listing_id: String,
    pub kind: String,
    pub slug: Option<String>,
    pub name: String,
    pub summary: String,
    pub description: Option<String>,
    pub icon_url: Option<String>,
    pub banner_url: Option<String>,
    #[serde(default)]
    pub categories: Vec<i16>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub language: Option<String>,
    /// A bot listing has no servers row, so no invite.
    #[serde(
        rename(deserialize = "servers"),
        default,
        deserialize_with = "invite_of",
        skip_serializing
    )]
    server: Option<InviteOf>,
    #[serde(skip_deserializing)]
    pub invite_code: Option<String>,
    /// Three dead reads in a row: the listing is out of every list until
    /// its owner gives a new invite.
    #[serde(skip_deserializing)]
    pub invite_dead: bool,
    pub vote_count: i64,
    pub status: i16,
    pub verified_at: Option<String>,
    pub created_at: String,
    /// The latest month with votes, which is this month only if it says so.
    #[serde(rename(deserialize = "listing_vote_months"), default)]
    pub latest_month: Vec<MonthVotes>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct InviteOf {
    invite_code: String,
    #[serde(default)]
    invite_failures: i16,
}

const DEAD_AFTER: i16 = 3;

/// PostgREST embeds the servers row as an object or a one-row array,
/// depending on whether it reads the foreign key as one-to-one.
fn invite_of<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<InviteOf>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Embed {
        One(InviteOf),
        Many(Vec<InviteOf>),
    }
    Ok(match Option::<Embed>::deserialize(d)? {
        Some(Embed::One(s)) => Some(s),
        Some(Embed::Many(v)) => v.into_iter().next(),
        None => None,
    })
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct VotedFor {
    pub kind: String,
    pub slug: Option<String>,
    pub name: String,
    pub icon_url: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct MyVote {
    pub listing_id: String,
    pub created_at: String,
    #[serde(rename(deserialize = "listings"))]
    pub listing: Option<VotedFor>,
}

/// One page of the public directory. `slug` and `month_votes` arrive with the
/// listings migration; until it runs they are absent and read as none.
#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct DirectoryServer {
    pub server_id: String,
    #[serde(default)]
    pub slug: Option<String>,
    pub name: String,
    pub summary: String,
    pub icon_url: Option<String>,
    pub banner_url: Option<String>,
    pub invite_code: String,
    #[serde(default)]
    pub categories: Vec<i16>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub vote_count: i64,
    #[serde(default)]
    pub month_votes: Option<i64>,
    pub member_count: Option<i64>,
    #[serde(default)]
    pub is_online: bool,
    #[serde(skip_serializing)]
    pub total_count: i64,
}

#[derive(Debug, Serialize)]
pub struct DirectoryQuery {
    pub p_limit: i32,
    pub p_page: i32,
    pub p_sort: String,
    pub p_category: Option<i16>,
}

/// As many as the daily cap, so the last day of votes is always all here.
const MY_VOTES_LIMIT: &str = "50";

#[derive(Debug, Serialize)]
pub struct Submission {
    pub p_server_id: String,
    pub p_name: String,
    pub p_summary: String,
    pub p_invite_code: String,
    pub p_description: Option<String>,
    pub p_icon_url: Option<String>,
    pub p_banner_url: Option<String>,
    pub p_categories: Vec<i16>,
    pub p_tags: Vec<String>,
    /// Left out when unset: the submit function before the listings
    /// migration has no slug, and PostgREST matches a function by its names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p_slug: Option<String>,
}

/// PostgREST's answer when the schema cache has no such function, table or
/// column: the migration that adds it has not run yet.
pub fn is_missing(error: &str) -> bool {
    ["PGRST202", "PGRST205", "PGRST200", "42703", "42P01"]
        .iter()
        .any(|code| error.contains(code))
}

#[derive(Deserialize)]
pub struct Listed {
    pub listing_id: String,
    pub owner_id: String,
}

impl Ballot {
    pub fn from_config(config: &SupabaseConfig) -> Option<Self> {
        if config.service_role_key.is_none() {
            tracing::warn!("Ballot disabled: no service role key");
            return None;
        }
        SupabaseClient::new(config.clone())
            .inspect_err(|e| tracing::error!("Failed to create Ballot: {}", e))
            .ok()
            .map(|client| Self { client })
    }

    pub fn client(&self) -> &SupabaseClient {
        &self.client
    }

    pub async fn rpc<T: DeserializeOwned>(
        &self,
        function: &str,
        args: serde_json::Value,
    ) -> Result<T, String> {
        self.rpc_rows(function, args)
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| format!("{function} returned no row"))
    }

    async fn post_rpc(
        &self,
        function: &str,
        args: &serde_json::Value,
    ) -> Result<reqwest::Response, String> {
        self.post_rpc_in("discordsh", function, args).await
    }

    async fn post_rpc_in(
        &self,
        schema: &str,
        function: &str,
        args: &serde_json::Value,
    ) -> Result<reqwest::Response, String> {
        let url = self.client.config().rpc_url(function);
        let headers = self.client.rpc_headers(schema)?;
        let response = self
            .client
            .client()
            .post(&url)
            .headers(headers)
            .json(args)
            .send()
            .await
            .map_err(|e| format!("{function} network error: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("{function} {} → {}", status, body));
        }
        Ok(response)
    }

    pub async fn rpc_rows<T: DeserializeOwned>(
        &self,
        function: &str,
        args: serde_json::Value,
    ) -> Result<Vec<T>, String> {
        self.post_rpc(function, &args)
            .await?
            .json()
            .await
            .map_err(|e| format!("{function} parse: {}", e))
    }

    /// A function returning a scalar is answered with the bare value, and
    /// one returning VOID with an empty body or `null`, never an array.
    pub async fn rpc_scalar(
        &self,
        function: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let text = self
            .post_rpc(function, &args)
            .await?
            .text()
            .await
            .map_err(|e| format!("{function} read: {}", e))?;
        if text.trim().is_empty() {
            return Ok(serde_json::Value::Null);
        }
        serde_json::from_str(&text).map_err(|e| format!("{function} parse: {}", e))
    }

    pub async fn select<T: DeserializeOwned>(
        &self,
        table: &str,
        query: &[(&str, &str)],
    ) -> Result<Vec<T>, String> {
        let url = format!("{}/{table}", self.client.config().rest_url());
        let headers = self.client.rpc_headers("discordsh")?;
        let response = self
            .client
            .client()
            .get(&url)
            .headers(headers)
            .query(query)
            .send()
            .await
            .map_err(|e| format!("{table} network error: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(format!("{table} {} → {}", status, body));
        }

        response
            .json()
            .await
            .map_err(|e| format!("{table} parse: {}", e))
    }

    /// Read with the service key, so the caller's id is the whole filter:
    /// it must come from a verified token, never from the request.
    pub async fn listings_of(&self, owner_id: &str) -> Result<Vec<MyListing>, String> {
        let owner = format!("eq.{owner_id}");
        let mut listings: Vec<MyListing> = self
            .select(
                "listings",
                &[
                    ("select", MY_LISTING_COLUMNS),
                    ("owner_id", &owner),
                    ("order", "created_at.desc"),
                    ("limit", "50"),
                    ("listing_vote_months.order", "month.desc"),
                    ("listing_vote_months.limit", "1"),
                ],
            )
            .await?;
        for l in &mut listings {
            if let Some(s) = l.server.take() {
                l.invite_dead = s.invite_failures >= DEAD_AFTER;
                l.invite_code = Some(s.invite_code);
            }
        }
        Ok(listings)
    }

    /// The Discord account linked to a user, read from auth.identities through
    /// the public proxy: profile is not a schema PostgREST serves.
    pub async fn discord_id_of(&self, user_id: &str) -> Result<Option<String>, String> {
        let function = "proxy_service_get_discord_provider_id";
        let text = self
            .post_rpc_in(
                "public",
                function,
                &serde_json::json!({ "p_user_id": user_id }),
            )
            .await?
            .text()
            .await
            .map_err(|e| format!("{function} read: {}", e))?;
        let value: serde_json::Value = if text.trim().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_str(&text).map_err(|e| format!("{function} parse: {}", e))?
        };
        Ok(value.as_str().map(str::to_string))
    }

    /// Which of these guilds already have a server listing, and who holds it:
    /// an owner whose guild someone else listed is offered the takeover.
    pub async fn listed_among(&self, guild_ids: &[&str]) -> Result<Vec<Listed>, String> {
        if guild_ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids = format!("in.({})", guild_ids.join(","));
        self.select(
            "listings",
            &[
                ("select", "listing_id,owner_id"),
                ("listing_id", &ids),
                ("kind", "eq.server"),
            ],
        )
        .await
    }

    /// Missing before the directory migration, and anyone it cannot vouch
    /// for is not staff.
    pub async fn is_staff(&self, user_id: &str) -> bool {
        match self
            .rpc_scalar("is_moderator", serde_json::json!({ "p_user_id": user_id }))
            .await
        {
            Ok(v) => v.as_bool().unwrap_or(false),
            Err(e) => {
                if !is_missing(&e) {
                    tracing::warn!("is_moderator failed: {}", e);
                }
                false
            }
        }
    }

    /// Set after a submit or an edit has passed, so the older submit
    /// functions with no language keep working.
    pub async fn set_language(&self, owner_id: &str, listing_id: &str, language: Option<&str>) {
        let args = serde_json::json!({
            "p_owner_id": owner_id,
            "p_listing_id": listing_id,
            "p_language": language,
        });
        match self
            .rpc_rows::<serde_json::Value>("service_set_language", args)
            .await
        {
            Ok(_) => {}
            Err(e) if is_missing(&e) => tracing::debug!("service_set_language missing: {}", e),
            Err(e) => tracing::warn!("service_set_language failed: {}", e),
        }
    }

    /// See `listings_of` on where `user_id` must come from.
    pub async fn votes_of(&self, user_id: &str) -> Result<Vec<MyVote>, String> {
        let user = format!("eq.{user_id}");
        self.select(
            "votes",
            &[
                (
                    "select",
                    "listing_id,created_at,listings(kind,slug,name,icon_url)",
                ),
                ("user_id", &user),
                ("order", "created_at.desc"),
                ("limit", MY_VOTES_LIMIT),
            ],
        )
        .await
    }

    /// The function clamps the page and falls back on an unknown sort, so the
    /// query is passed through as asked.
    pub async fn directory(&self, q: &DirectoryQuery) -> Result<Vec<DirectoryServer>, String> {
        let args = serde_json::to_value(q).map_err(|e| e.to_string())?;
        self.rpc_rows("service_list_servers", args).await
    }

    pub async fn cast(&self, listing_id: &str, user_id: &str) -> Result<Outcome, String> {
        self.rpc(
            "service_cast_vote",
            serde_json::json!({ "p_listing_id": listing_id, "p_user_id": user_id }),
        )
        .await
    }

    pub async fn submit(&self, owner_id: &str, s: &Submission) -> Result<ServerOutcome, String> {
        let mut args = serde_json::to_value(s).map_err(|e| e.to_string())?;
        args["p_owner_id"] = owner_id.into();
        self.rpc("service_submit_server", args).await
    }

    pub async fn update(&self, owner_id: &str, s: &Submission) -> Result<ServerOutcome, String> {
        let mut args = serde_json::to_value(s).map_err(|e| e.to_string())?;
        args["p_owner_id"] = owner_id.into();
        self.rpc("service_update_server", args).await
    }

    pub async fn verify(
        &self,
        server_id: &str,
        user_id: &str,
        guild_owner_id: &str,
        member_count: Option<i64>,
    ) -> Result<ServerOutcome, String> {
        self.rpc(
            "service_verify_server",
            serde_json::json!({
                "p_server_id": server_id,
                "p_user_id": user_id,
                "p_guild_owner_id": guild_owner_id,
                "p_member_count": member_count,
            }),
        )
        .await
    }
}
