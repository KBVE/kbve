//! A player's name and key inside a `ConnectToken`'s `user_data`, which
//! netcode signs and encrypts so the client can neither alter nor read it.
//! Layout: one length byte, then UTF-8, zero-padded; the last byte before the
//! key says who filled it, and the key is the last [`PLAYER_KEY_BYTES`], all
//! zero for nobody's.

use lightyear::netcode::{Key, USER_DATA_BYTES};

/// Sixteen because a Supabase `sub` is a UUID, and a guest hash is made to fit
/// beside one: the world keys a body by these bytes and does not care which
/// kind of player minted them.
pub const PLAYER_KEY_BYTES: usize = 16;

/// Who a returning player is. Server-side only: it leaves this process solely
/// inside the encrypted token, which is why an unkeyed-looking hash suffices
/// for the guest half.
pub type PlayerKey = [u8; PLAYER_KEY_BYTES];

/// In bytes. Bounds the encoding, not a rule about names.
pub const MAX_NAME_BYTES: usize = USER_DATA_BYTES - 2 - PLAYER_KEY_BYTES;

/// The most characters of a name kept, wherever it came from.
#[cfg(feature = "deploy")]
pub const NAME_CHARS: usize = 32;

/// `raw` without control or invisible characters, at most `most` of them,
/// trimmed: a bidi override or zero-width space makes one name look like another.
#[cfg(feature = "deploy")]
pub fn cleaned(raw: &str, most: usize) -> Option<String> {
    let kept: String = raw
        .chars()
        .filter(|c| !c.is_control() && !invisible(*c))
        .collect();
    let kept: String = kept.trim().chars().take(most).collect();
    let kept = kept.trim();
    (!kept.is_empty()).then(|| kept.to_string())
}

#[cfg(feature = "deploy")]
fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
    )
}

const KEY_AT: usize = USER_DATA_BYTES - PLAYER_KEY_BYTES;
const KIND_AT: usize = KEY_AT - 1;

/// Who filled the key. Not a rule the world enforces yet; it is what the world
/// will read once a character belongs to a row somewhere. A byte this build
/// does not know reads as a guest, so a corrupt or newer kind never promotes
/// anybody.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Guest,
    Account,
    Steam,
}

impl Kind {
    #[cfg_attr(
        all(not(feature = "deploy"), not(test)),
        expect(dead_code, reason = "only the door mints an identity")
    )]
    fn byte(self) -> u8 {
        match self {
            Self::Guest => 0,
            Self::Account => 1,
            Self::Steam => 2,
        }
    }

    fn of(byte: u8) -> Self {
        match byte {
            1 => Self::Account,
            2 => Self::Steam,
            _ => Self::Guest,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub key: Option<PlayerKey>,
    pub kind: Kind,
}

impl Identity {
    /// Truncates an overlong name on a char boundary rather than refusing,
    /// so a cosmetic problem never blocks a login.
    #[cfg_attr(
        all(not(feature = "deploy"), not(test)),
        expect(dead_code, reason = "only the door mints an identity")
    )]
    pub fn to_user_data(&self) -> [u8; USER_DATA_BYTES] {
        let mut buf = [0u8; USER_DATA_BYTES];

        let mut end = self.name.len().min(MAX_NAME_BYTES);
        while end > 0 && !self.name.is_char_boundary(end) {
            end -= 1;
        }
        let name = &self.name.as_bytes()[..end];

        buf[0] = end as u8;
        buf[1..=end].copy_from_slice(name);
        if let Some(key) = self.key {
            buf[KEY_AT..].copy_from_slice(&key);
            buf[KIND_AT] = self.kind.byte();
        }
        buf
    }

    /// `None` for a buffer this did not write. The NUL check catches a length
    /// byte pointing into the zero padding, which is in range and valid UTF-8.
    pub fn from_user_data(buf: &[u8; USER_DATA_BYTES]) -> Option<Self> {
        let len = buf[0] as usize;
        if len == 0 || len > MAX_NAME_BYTES {
            return None;
        }

        let name = String::from_utf8(buf[1..=len].to_vec()).ok()?;
        if name.contains('\0') {
            return None;
        }

        let key: PlayerKey = buf[KEY_AT..].try_into().ok()?;
        let key = (key != [0; PLAYER_KEY_BYTES]).then_some(key);

        Some(Self {
            name,
            key,
            kind: if key.is_some() {
                Kind::of(buf[KIND_AT])
            } else {
                Kind::Guest
            },
        })
    }

    /// Somebody other than this process vouched for the key.
    pub fn signed_in(&self) -> bool {
        self.kind != Kind::Guest
    }

    #[cfg_attr(
        all(not(feature = "deploy"), not(test)),
        expect(dead_code, reason = "only the door mints an identity")
    )]
    pub fn guest(server_key: &Key, secret: &str) -> Self {
        let key = guest_key(server_key, secret);
        Self {
            name: guest_name(&key),
            key: Some(key),
            kind: Kind::Guest,
        }
    }

    /// A player Supabase vouched for.
    ///
    /// Only `account` mints one, and only a build that can verify a token
    /// calls it. The UUID is the key itself rather than a
    /// hash of it, so the same account is the same body on every fleet.
    #[cfg_attr(
        all(not(feature = "supabase"), not(test)),
        expect(dead_code, reason = "nothing vouches for a player in this build")
    )]
    pub fn account(id: PlayerKey, name: String) -> Self {
        Self {
            name,
            key: Some(id),
            kind: Kind::Account,
        }
    }

    /// A player Steam vouched for. Not hashed with the server key, so the same
    /// Steam user is the same body on every fleet.
    pub fn steam(steamid: u64, name: String) -> Self {
        Self {
            name,
            key: Some(steam_key(steamid)),
            kind: Kind::Steam,
        }
    }

    /// The SteamID [`steam_key`] was built from, for a Steam player only.
    #[cfg(feature = "deploy")]
    pub fn steamid(&self) -> Option<u64> {
        let key = self.key.filter(|_| self.kind == Kind::Steam)?;
        Some(u64::from_le_bytes(key[..8].try_into().ok()?))
    }
}

/// The steamid leads so [`seed_of`] differs between players. The tag after it
/// is never an RFC 4122 variant, so no Supabase `sub` lands on the same key.
pub fn steam_key(steamid: u64) -> PlayerKey {
    let mut key = [0u8; PLAYER_KEY_BYTES];
    key[..8].copy_from_slice(&steamid.to_le_bytes());
    key[8..13].copy_from_slice(b"steam");
    key
}

/// Mixed with the server's key so a secret means nothing to another fleet,
/// and so nobody holding a name can search for a secret that lands on it.
/// FNV-1a 128 then a finaliser: no crypto crate is linked, and the output is
/// never shown to anyone who could grind against it.
#[cfg_attr(
    all(not(feature = "deploy"), not(test)),
    expect(dead_code, reason = "only the door mints an identity")
)]
pub fn guest_key(server_key: &Key, secret: &str) -> PlayerKey {
    const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

    let mut hash = OFFSET;
    for byte in server_key.iter().chain(&[0xff]).chain(secret.as_bytes()) {
        hash ^= u128::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    let (high, low) = ((hash >> 64) as u64, hash as u64);
    let high = mix(high ^ low.rotate_left(31));
    let low = mix(low ^ high);
    ((u128::from(high) << 64) | u128::from(low)).to_le_bytes()
}

#[cfg_attr(
    all(not(feature = "deploy"), not(test)),
    expect(dead_code, reason = "only the door mints an identity")
)]
pub fn guest_name(key: &PlayerKey) -> String {
    format!("guest-{:06x}", seed_of(key) & 0xFF_FFFF)
}

pub fn seed_of(key: &PlayerKey) -> u64 {
    mix(u64::from_le_bytes(
        key[..8].try_into().expect("eight bytes"),
    ))
}

/// murmur3's fmix64: FNV's low bits barely depend on the last bytes in.
fn mix(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^ (x >> 33)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_survives_the_round_trip() {
        let identity = Identity {
            name: "guest-4f2a91".to_string(),
            key: None,
            kind: Kind::Guest,
        };

        let read = Identity::from_user_data(&identity.to_user_data());

        assert_eq!(read, Some(identity));
    }

    /// What every token the development client mints looks like.
    #[test]
    fn an_empty_buffer_is_nobody() {
        assert_eq!(Identity::from_user_data(&[0u8; USER_DATA_BYTES]), None);
    }

    #[test]
    fn an_overlong_name_is_cut_where_utf8_allows() {
        // Three bytes each, so the limit does not fall on a boundary.
        let identity = Identity {
            name: "☃".repeat(MAX_NAME_BYTES),
            key: Some([7; PLAYER_KEY_BYTES]),
            kind: Kind::Guest,
        };

        let read = Identity::from_user_data(&identity.to_user_data())
            .expect("a truncated name should still be readable");

        assert!(identity.name.starts_with(&read.name));
        assert!(!read.name.is_empty());
        assert_eq!(read.key, identity.key, "a long name ate the key");
    }

    #[test]
    fn a_key_survives_the_round_trip() {
        let identity = Identity::guest(&[0; 32], "a-secret-of-some-length-000000000");

        let read = Identity::from_user_data(&identity.to_user_data());

        assert_eq!(read, Some(identity));
    }

    #[test]
    fn a_secret_is_the_same_guest_every_time() {
        let secret = "0123456789abcdef0123456789abcdef";
        assert_eq!(
            Identity::guest(&[0; 32], secret),
            Identity::guest(&[0; 32], secret)
        );
    }

    #[test]
    fn another_secret_is_somebody_else() {
        let one = Identity::guest(&[0; 32], "0123456789abcdef0123456789abcdef");
        let two = Identity::guest(&[0; 32], "0123456789abcdef0123456789abcdee");

        assert_ne!(one.key, two.key);
        assert_ne!(one.name, two.name);
    }

    #[test]
    fn a_secret_means_nothing_to_another_server() {
        let secret = "0123456789abcdef0123456789abcdef";
        assert_ne!(guest_key(&[0; 32], secret), guest_key(&[1; 32], secret));
    }

    #[test]
    fn an_account_is_read_back_as_one() {
        let identity = Identity::account([3; PLAYER_KEY_BYTES], "sabin".to_string());

        let read = Identity::from_user_data(&identity.to_user_data());

        assert_eq!(read, Some(identity));
    }

    /// The kind byte is the only difference, and it has to be enough: a guest
    /// must never read back as a signed-in player.
    #[test]
    fn a_guest_with_an_account_shaped_key_is_still_a_guest() {
        let identity = Identity {
            name: "guest-4f2a91".to_string(),
            key: Some([3; PLAYER_KEY_BYTES]),
            kind: Kind::Guest,
        };

        let read = Identity::from_user_data(&identity.to_user_data())
            .expect("a keyed guest should be readable");

        assert!(!read.signed_in());
    }

    #[test]
    fn a_steam_player_is_read_back_as_one() {
        let identity = Identity::steam(76_561_197_960_287_930, "gabe".to_string());

        let read = Identity::from_user_data(&identity.to_user_data());

        assert_eq!(read, Some(identity));
    }

    #[test]
    fn a_steamid_is_the_same_player_every_time_and_nobody_else() {
        let one = steam_key(76_561_197_960_287_930);

        assert_eq!(one, steam_key(76_561_197_960_287_930));
        assert_ne!(one, steam_key(76_561_197_960_287_931));
        assert_ne!(
            seed_of(&one),
            seed_of(&steam_key(76_561_197_960_287_931)),
            "every steam player would arrive on the same spot"
        );
    }

    #[test]
    fn a_kind_this_build_does_not_know_is_a_guest() {
        let mut buf = Identity::guest(&[0; 32], "0123456789abcdef0123456789abcdef").to_user_data();
        buf[KIND_AT] = 0xEE;

        assert!(!Identity::from_user_data(&buf).unwrap().signed_in());
    }

    /// `u8::MAX` passes the range check and the padding decodes as UTF-8.
    #[test]
    fn a_length_past_the_end_is_nobody() {
        let mut buf = [0u8; USER_DATA_BYTES];
        buf[0] = u8::MAX;

        assert_eq!(Identity::from_user_data(&buf), None);
    }

    #[test]
    fn a_real_name_with_a_lying_length_is_nobody() {
        let mut buf = [0u8; USER_DATA_BYTES];
        buf[0] = u8::MAX;
        buf[1..6].copy_from_slice(b"guest");

        assert_eq!(Identity::from_user_data(&buf), None);
    }
}
