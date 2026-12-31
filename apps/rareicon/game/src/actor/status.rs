//! Status slugs shared by `spelldb`, `itemdb` and `npcdb`. A slug outside
//! `kbve.item.v1.StatusEffectKind` decodes to `UNSPECIFIED` and silently does
//! nothing, so `crate::docs` holds these to the enum and to every row naming them.

/// Not read at runtime: systems match on the components. This exists so the
/// tables have one spelling to be checked against.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(
    dead_code,
    reason = "the systems match on the components; this is the tables' end of it"
)]
pub enum Status {
    Poisoned,
    Shielded,
}

#[allow(
    dead_code,
    reason = "the systems match on the components; this is the tables' end of it"
)]
impl Status {
    pub const ALL: [Status; 2] = [Status::Poisoned, Status::Shielded];

    pub fn slug(self) -> &'static str {
        match self {
            Status::Poisoned => "poison",
            Status::Shielded => "shielded",
        }
    }

    /// Spelled out rather than derived from [`Self::slug`]: the two only
    /// happen to match today.
    pub fn kind(self) -> &'static str {
        match self {
            Status::Poisoned => "STATUS_EFFECT_KIND_POISON",
            Status::Shielded => "STATUS_EFFECT_KIND_SHIELDED",
        }
    }
}
