//! What a player holds on Steam, and this server handing them one more.
//!
//! Only cosmetics: a save is where everything else a player owns is kept, and
//! Steam's copy of it would be a second opinion. An itemdef is the row's key,
//! as `apps/rareicon/game/steam/itemdefs.json` writes it.
//!
//! Server to server like the ticket, and a client is never taken at its word
//! about what it owns.

// Nothing grants or reads yet: the schema is not live on any app.
#![cfg_attr(not(test), allow(dead_code))]

use rareicon_world::items::{self, ItemKey};
use steam_webapi::Refusal;

use super::Steam;

/// One stack in a player's Steam inventory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// The stack itself, which is what a consume or a trade names.
    pub itemid: u64,
    pub key: ItemKey,
    pub quantity: u32,
}

impl Steam {
    /// Every cosmetic `steamid` holds under `app`.
    pub async fn holds(&self, steamid: u64, app: u32) -> Result<Vec<Held>, Refusal> {
        if !self.api.serves(app) {
            return Err(Refusal::App);
        }
        let query = format!("appid={app}&steamid={steamid}");
        held_in(
            &self
                .api
                .get("/IInventoryService/GetInventory/v1/", &query)
                .await?,
        )
    }

    /// One of `key` to `steamid`. `request` names the grant, and Steam answers
    /// a repeat of it with what the first made, so a retry gives nothing twice.
    pub async fn grant(
        &self,
        steamid: u64,
        app: u32,
        key: ItemKey,
        request: u64,
    ) -> Result<Vec<Held>, Refusal> {
        if !self.api.serves(app) {
            return Err(Refusal::App);
        }
        if !items::cosmetics().contains(&key) {
            return Err(Refusal::Item);
        }
        let form = format!(
            "appid={app}&steamid={steamid}&itemdefid%5B0%5D={}&requestid={request}&notify=1",
            key.0
        );
        held_in(
            &self
                .api
                .post("/IInventoryService/AddItem/v1/", &form)
                .await?,
        )
    }
}

/// `item_json` is JSON inside JSON, and has been both one encoded list and a
/// list of encoded items. A stack that is not a cosmetic row is left out: it
/// is an itemdef this build does not know, not a broken answer.
fn held_in(body: &[u8]) -> Result<Vec<Held>, Refusal> {
    let body: serde_json::Value = serde_json::from_slice(body).map_err(|_| Refusal::Unreadable)?;
    let response = &body["response"];
    if response["success"].as_bool() == Some(false) {
        return Err(Refusal::Steam(
            response["error"].as_str().unwrap_or("").to_string(),
        ));
    }
    let mut stacks = Vec::new();
    match &response["item_json"] {
        serde_json::Value::Null => {}
        serde_json::Value::Array(each) => {
            for one in each {
                stacks.extend(decoded(one)?);
            }
        }
        whole => stacks = decoded(whole)?,
    }

    let known = items::cosmetics();
    Ok(stacks
        .iter()
        .filter_map(|stack| {
            let key = ItemKey(u16::try_from(number(&stack["itemdefid"])?).ok()?);
            Some(Held {
                itemid: number(&stack["itemid"])?,
                key,
                quantity: u32::try_from(number(&stack["quantity"])?).ok()?,
            })
        })
        .filter(|held| known.contains(&held.key) && held.quantity > 0)
        .collect())
}

fn decoded(value: &serde_json::Value) -> Result<Vec<serde_json::Value>, Refusal> {
    let value = match value.as_str() {
        Some(encoded) => serde_json::from_str(encoded).map_err(|_| Refusal::Unreadable)?,
        None => value.clone(),
    };
    Ok(match value {
        serde_json::Value::Array(stacks) => stacks,
        one => vec![one],
    })
}

/// Steam writes a 64-bit id as a string and a count as a number.
fn number(value: &serde_json::Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|said| said.parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steam::unreachable;

    fn stack(itemid: u64, itemdef: u16, quantity: u32) -> String {
        format!(r#"{{"itemid":"{itemid}","itemdefid":"{itemdef}","quantity":{quantity}}}"#)
    }

    fn answer(item_json: &serde_json::Value) -> Vec<u8> {
        serde_json::json!({ "response": { "success": true, "item_json": item_json } })
            .to_string()
            .into_bytes()
    }

    #[test]
    fn a_stack_that_is_no_cosmetic_row_is_left_out() {
        // Until a row is a cosmetic the answer is nobody's, in either
        // encoding, and never an error.
        let relic = items::item::SIGIL_OF_THE_BULWARK.0;
        let whole = serde_json::json!(format!("[{}]", stack(7, relic, 1)));
        let each = serde_json::json!([stack(7, relic, 1), stack(8, u16::MAX, 2)]);

        for item_json in [whole, each] {
            let held = held_in(&answer(&item_json)).expect("a readable answer");
            assert!(
                held.iter()
                    .all(|held| items::cosmetics().contains(&held.key))
            );
            assert!(held.iter().all(|held| held.key.0 != u16::MAX));
        }
    }

    #[test]
    fn an_empty_inventory_is_not_a_refusal() {
        assert_eq!(held_in(br#"{"response":{}}"#), Ok(vec![]));
        assert_eq!(held_in(&answer(&serde_json::json!("[]"))), Ok(vec![]));
    }

    #[test]
    fn steam_saying_no_is_a_refusal_in_its_words() {
        let body = br#"{"response":{"success":false,"error":"Invalid itemdefid"}}"#;

        assert_eq!(
            held_in(body),
            Err(Refusal::Steam("Invalid itemdefid".to_string()))
        );
        assert_eq!(held_in(b"<html>"), Err(Refusal::Unreadable));
        assert_eq!(
            held_in(&answer(&serde_json::json!("not json"))),
            Err(Refusal::Unreadable)
        );
    }

    #[test]
    fn an_id_is_read_as_a_string_or_a_number() {
        assert_eq!(
            number(&serde_json::json!("76561197960287930")),
            Some(76_561_197_960_287_930)
        );
        assert_eq!(number(&serde_json::json!(3)), Some(3));
        assert_eq!(number(&serde_json::json!(-1)), None);
    }

    #[tokio::test]
    async fn nothing_but_a_cosmetic_is_granted_and_steam_is_not_asked() {
        let steam = unreachable(vec![2_238_370]);
        let relic = items::item::SIGIL_OF_THE_BULWARK;

        assert_eq!(
            steam.grant(1, 2_238_370, relic, 1).await,
            Err(Refusal::Item)
        );
        assert_eq!(steam.grant(1, 480, relic, 1).await, Err(Refusal::App));
        assert_eq!(steam.holds(1, 480).await, Err(Refusal::App));
    }
}
