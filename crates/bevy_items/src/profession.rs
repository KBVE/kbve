use std::collections::HashMap;
use std::sync::OnceLock;

use kbve_proto::kbve::profession::v1::{CurveKind, ProfessionCategory, ProfessionRegistry};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct RawRoot {
    professions: Vec<RawProfession>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawProfession {
    #[serde(rename = "ref")]
    ref_: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    emoji: Option<String>,
    #[serde(default)]
    experience_curve: Option<RawExperienceCurve>,
    #[serde(default)]
    actions: Vec<RawAction>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawExperienceCurve {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    base_xp: u64,
    #[serde(default)]
    growth_factor: f64,
    #[serde(default)]
    max_level: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAction {
    #[serde(rename = "ref")]
    ref_: String,
    #[serde(default)]
    required_level: u32,
    #[serde(default)]
    xp_reward: u32,
    #[serde(default)]
    resource_node_ref: Option<String>,
    #[serde(default)]
    inputs: Vec<RawItemStack>,
    #[serde(default)]
    outputs: Vec<RawItemStack>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawItemStack {
    item_ref: String,
    quantity: u32,
}

#[derive(Debug)]
pub enum ProfessionLoadError {
    Parse(serde_json::Error),
    Decode(prost::DecodeError),
}

impl std::fmt::Display for ProfessionLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "professiondb JSON parse error: {e}"),
            Self::Decode(e) => write!(f, "professiondb proto decode error: {e}"),
        }
    }
}

impl std::error::Error for ProfessionLoadError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatherInfo {
    pub skill_ref: String,
    pub required_level: u32,
    pub xp_reward: u32,
    pub resource_node_ref: String,
}

/// Profession metadata — the skill definition side of professiondb, used by
/// engines to build their skill registry from data instead of hardcoding it.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfessionInfo {
    pub r#ref: String,
    pub name: String,
    pub category: String,
    pub emoji: Option<String>,
    pub max_level: u32,
    pub curve: Option<ProfessionCurve>,
    /// The level a hired hand of it works at.
    pub trade_level: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProfessionCurve {
    pub kind: String,
    pub base_xp: u64,
    pub growth_factor: f64,
    pub max_level: u32,
}

/// The action performed against a resource node, whole.
///
/// [`GatherInfo`] is keyed by what comes out and keeps only the price; a game
/// standing at a node needs the rest -- the tools, the time, and every output
/// with its chance.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeAction {
    pub action_ref: String,
    pub skill_ref: String,
    pub required_level: u32,
    pub xp_reward: u32,
    pub duration_ms: Option<u32>,
    pub tool_refs: Vec<String>,
    pub outputs: Vec<Yield>,
    pub outgrown_level: Option<u32>,
    pub spare_per_level: f32,
    pub care_per_level: f32,
}

impl NodeAction {
    /// What one go at the node pays: each output that came up, and how many.
    ///
    /// `roll` answers from nought to one and is asked once for every output
    /// with a chance, so the caller decides whose dice they are.
    pub fn roll(&self, mut roll: impl FnMut() -> f32) -> Vec<(&str, u32)> {
        self.outputs
            .iter()
            .filter(|output| output.chance.is_none_or(|chance| roll() < chance))
            .map(|output| (output.item_ref.as_str(), output.quantity))
            .collect()
    }
}

/// One output of an action.
#[derive(Debug, Clone, PartialEq)]
pub struct Yield {
    pub item_ref: String,
    pub quantity: u32,
    /// From nought to one. `None` is certain.
    pub chance: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompressInfo {
    pub target_ref: String,
    pub ratio: u32,
}

#[derive(Debug, Default)]
pub struct ProfessionDb {
    professions: Vec<ProfessionInfo>,
    gather: HashMap<String, GatherInfo>,
    compress: HashMap<String, CompressInfo>,
    nodes: HashMap<String, NodeAction>,
}

impl ProfessionDb {
    pub fn from_json(json_str: &str) -> Result<Self, ProfessionLoadError> {
        let root: RawRoot = serde_json::from_str(json_str).map_err(ProfessionLoadError::Parse)?;

        let mut professions = Vec::with_capacity(root.professions.len());
        let mut gather = HashMap::new();
        let mut compress = HashMap::new();

        for profession in &root.professions {
            professions.push(ProfessionInfo {
                r#ref: profession.ref_.clone(),
                name: if profession.name.is_empty() {
                    profession.ref_.clone()
                } else {
                    profession.name.clone()
                },
                category: normalize_category(&profession.category),
                emoji: profession.emoji.clone(),
                max_level: profession
                    .experience_curve
                    .as_ref()
                    .map(|c| c.max_level)
                    .filter(|l| *l > 0)
                    .unwrap_or(99),
                trade_level: 0,
                curve: profession.experience_curve.as_ref().and_then(|c| {
                    let kind = normalize_curve_kind(&c.kind);
                    if kind.is_empty() {
                        None
                    } else {
                        Some(ProfessionCurve {
                            kind,
                            base_xp: c.base_xp,
                            growth_factor: c.growth_factor,
                            max_level: if c.max_level > 0 { c.max_level } else { 99 },
                        })
                    }
                }),
            });

            for action in &profession.actions {
                if action.ref_.starts_with("gather-") {
                    let resource_node_ref = action.resource_node_ref.clone().unwrap_or_default();
                    for output in &action.outputs {
                        gather
                            .entry(output.item_ref.clone())
                            .or_insert_with(|| GatherInfo {
                                skill_ref: profession.ref_.clone(),
                                required_level: action.required_level,
                                xp_reward: action.xp_reward,
                                resource_node_ref: resource_node_ref.clone(),
                            });
                    }
                } else if action.ref_.starts_with("compress-")
                    && let (Some(input), Some(output)) =
                        (action.inputs.first(), action.outputs.first())
                {
                    compress
                        .entry(input.item_ref.clone())
                        .or_insert_with(|| CompressInfo {
                            target_ref: output.item_ref.clone(),
                            ratio: input.quantity,
                        });
                }
            }
        }

        Ok(Self {
            professions,
            gather,
            compress,
            nodes: HashMap::new(),
        })
    }

    /// Decodes a `ProfessionRegistry`, as `kbve-registry` bakes it.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProfessionLoadError> {
        use prost::Message;
        ProfessionRegistry::decode(bytes)
            .map(|registry| Self::from_proto(&registry))
            .map_err(ProfessionLoadError::Decode)
    }

    /// Reads a registry already decoded.
    ///
    /// Unlike [`Self::from_json`], an item is filed as a gather only where it
    /// is certain: a by-product with a chance is not what an action is for,
    /// and filing it first-wins made a 4% emerald a copper vein's whole yield.
    pub fn from_proto(registry: &ProfessionRegistry) -> Self {
        let mut professions = Vec::with_capacity(registry.professions.len());
        let mut gather = HashMap::new();
        let mut compress = HashMap::new();
        let mut nodes = HashMap::new();

        for profession in &registry.professions {
            let curve = profession.experience_curve.as_ref().and_then(|c| {
                let kind = CurveKind::try_from(c.kind)
                    .map(|kind| normalize_curve_kind(kind.as_str_name()))
                    .unwrap_or_default();
                (!kind.is_empty()).then(|| ProfessionCurve {
                    kind,
                    base_xp: u64::from(c.base_xp),
                    growth_factor: f64::from(c.growth_factor.unwrap_or(1.0)),
                    max_level: if c.max_level > 0 { c.max_level } else { 99 },
                })
            });
            professions.push(ProfessionInfo {
                r#ref: profession.r#ref.clone(),
                name: if profession.name.is_empty() {
                    profession.r#ref.clone()
                } else {
                    profession.name.clone()
                },
                category: ProfessionCategory::try_from(profession.category)
                    .map(|category| normalize_category(category.as_str_name()))
                    .unwrap_or_default(),
                emoji: profession.emoji.clone(),
                max_level: curve
                    .as_ref()
                    .map(|c| c.max_level)
                    .or((profession.max_level > 0).then_some(profession.max_level))
                    .unwrap_or(99),
                curve,
                trade_level: profession.trade_level.unwrap_or(0),
            });

            for action in &profession.actions {
                if let Some(node) = action
                    .resource_node_ref
                    .as_deref()
                    .filter(|n| !n.is_empty())
                {
                    nodes.entry(node.to_string()).or_insert_with(|| NodeAction {
                        action_ref: action.r#ref.clone(),
                        skill_ref: profession.r#ref.clone(),
                        required_level: action.required_level,
                        xp_reward: action.xp_reward,
                        duration_ms: action.duration_ms,
                        tool_refs: action.tool_refs.clone(),
                        outputs: action
                            .outputs
                            .iter()
                            .map(|output| Yield {
                                item_ref: output.item_ref.clone(),
                                quantity: output.quantity,
                                chance: output.chance,
                            })
                            .collect(),
                        outgrown_level: action.outgrown_level,
                        spare_per_level: action.spare_per_level.unwrap_or(0.0),
                        care_per_level: action.care_per_level.unwrap_or(0.0),
                    });
                }
                if action.r#ref.starts_with("gather-") {
                    let resource_node_ref = action.resource_node_ref.clone().unwrap_or_default();
                    for output in action.outputs.iter().filter(|o| o.chance.is_none()) {
                        gather
                            .entry(output.item_ref.clone())
                            .or_insert_with(|| GatherInfo {
                                skill_ref: profession.r#ref.clone(),
                                required_level: action.required_level,
                                xp_reward: action.xp_reward,
                                resource_node_ref: resource_node_ref.clone(),
                            });
                    }
                } else if action.r#ref.starts_with("compress-")
                    && let (Some(input), Some(output)) =
                        (action.inputs.first(), action.outputs.first())
                {
                    compress
                        .entry(input.item_ref.clone())
                        .or_insert_with(|| CompressInfo {
                            target_ref: output.item_ref.clone(),
                            ratio: input.quantity,
                        });
                }
            }
        }

        Self {
            professions,
            gather,
            compress,
            nodes,
        }
    }

    pub fn professions(&self) -> &[ProfessionInfo] {
        &self.professions
    }

    pub fn profession(&self, profession_ref: &str) -> Option<&ProfessionInfo> {
        self.professions.iter().find(|p| p.r#ref == profession_ref)
    }

    pub fn gather(&self, item_ref: &str) -> Option<&GatherInfo> {
        self.gather.get(item_ref)
    }

    pub fn compress(&self, item_ref: &str) -> Option<&CompressInfo> {
        self.compress.get(item_ref)
    }

    /// What is done to a resource node, by its mapdb ref. Filled by
    /// [`Self::from_proto`] only.
    pub fn at_node(&self, node_ref: &str) -> Option<&NodeAction> {
        self.nodes.get(node_ref)
    }

    /// The skill and level `node_ref` asks that a body falls short of, by
    /// `level` -- its level in a skill, by the skill's ref -- or `None` for a
    /// body that may work it and a node nothing is done to. The one gate the
    /// authority and the client both hold a gatherer to.
    pub fn short_of(&self, node_ref: &str, level: impl FnOnce(&str) -> u32) -> Option<(&str, u32)> {
        let action = self.at_node(node_ref)?;
        (level(&action.skill_ref) < action.required_level)
            .then_some((action.skill_ref.as_str(), action.required_level))
    }

    pub fn gather_len(&self) -> usize {
        self.gather.len()
    }

    /// Every gatherable item paired with what it takes and pays. Ordering
    /// follows the underlying map and is not stable — sort if you need it.
    pub fn gather_iter(&self) -> impl Iterator<Item = (&str, &GatherInfo)> {
        self.gather.iter().map(|(k, v)| (k.as_str(), v))
    }

    pub fn compress_len(&self) -> usize {
        self.compress.len()
    }

    pub fn is_empty(&self) -> bool {
        self.professions.is_empty() && self.gather.is_empty() && self.compress.is_empty()
    }

    pub fn validate_skill_refs<F: Fn(&str) -> bool>(&self, is_known: F) -> Result<(), Vec<String>> {
        let mut missing: Vec<String> = self
            .gather
            .values()
            .map(|g| g.skill_ref.clone())
            .filter(|r| !is_known(r))
            .collect();
        missing.sort();
        missing.dedup();
        if missing.is_empty() {
            Ok(())
        } else {
            Err(missing)
        }
    }
}

/// `PROFESSION_CATEGORY_GATHERING` -> `gathering`.
fn normalize_category(raw: &str) -> String {
    raw.strip_prefix("PROFESSION_CATEGORY_")
        .unwrap_or(raw)
        .to_ascii_lowercase()
}

fn normalize_curve_kind(raw: &str) -> String {
    let normalized = raw
        .strip_prefix("CURVE_KIND_")
        .unwrap_or(raw)
        .to_ascii_lowercase();
    if normalized == "unspecified" {
        String::new()
    } else {
        normalized
    }
}

static PROFESSION_DB_REF: OnceLock<&'static ProfessionDb> = OnceLock::new();

pub fn init_profession_db(db: &'static ProfessionDb) {
    let _ = PROFESSION_DB_REF.set(db);
}

pub fn get_profession_db() -> Option<&'static ProfessionDb> {
    PROFESSION_DB_REF.get().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"
    {
        "professions": [
            {
                "ref": "mining",
                "key": 1,
                "name": "Mining",
                "category": "PROFESSION_CATEGORY_GATHERING",
                "emoji": "⛏️",
                "experienceCurve": {"kind": "CURVE_KIND_POLYNOMIAL", "baseXp": 50, "growthFactor": 1.6, "maxLevel": 99},
                "actions": [
                    {
                        "ref": "gather-copper-ore",
                        "key": 15,
                        "name": "Mine Copper Ore",
                        "requiredLevel": 1,
                        "xpReward": 18,
                        "durationMs": 3000,
                        "resourceNodeRef": "copper-vein",
                        "toolRefs": ["pickaxe"],
                        "outputs": [{"itemRef": "copper-ore", "quantity": 1}]
                    }
                ]
            },
            {
                "ref": "cooking",
                "key": 2,
                "name": "Cooking",
                "actions": [
                    {
                        "ref": "compress-berry",
                        "key": 44,
                        "name": "Compress Berry",
                        "requiredLevel": 0,
                        "xpReward": 0,
                        "inputs": [{"itemRef": "berry", "quantity": 100}],
                        "outputs": [{"itemRef": "meal", "quantity": 1}]
                    }
                ]
            }
        ]
    }
    "#;

    #[test]
    fn loads_gather_and_compress() {
        let db = ProfessionDb::from_json(FIXTURE).unwrap();

        assert_eq!(db.gather_len(), 1);
        assert_eq!(db.compress_len(), 1);
        assert!(!db.is_empty());

        let gather = db.gather("copper-ore").unwrap();
        assert_eq!(gather.skill_ref, "mining");
        assert_eq!(gather.required_level, 1);
        assert_eq!(gather.xp_reward, 18);
        assert_eq!(gather.resource_node_ref, "copper-vein");

        let compress = db.compress("berry").unwrap();
        assert_eq!(compress.target_ref, "meal");
        assert_eq!(compress.ratio, 100);

        assert!(db.gather("nonexistent").is_none());
        assert!(db.compress("nonexistent").is_none());
    }

    #[test]
    fn exposes_profession_metadata() {
        let db = ProfessionDb::from_json(FIXTURE).unwrap();

        assert_eq!(db.professions().len(), 2);

        let mining = db.profession("mining").unwrap();
        assert_eq!(mining.name, "Mining");
        assert_eq!(mining.category, "gathering");
        assert_eq!(mining.emoji.as_deref(), Some("⛏️"));
        assert_eq!(mining.max_level, 99);

        // Missing category/curve fall back instead of failing the parse.
        let cooking = db.profession("cooking").unwrap();
        assert_eq!(cooking.category, "");
        assert_eq!(cooking.max_level, 99);

        assert!(db.profession("nonexistent").is_none());
    }

    #[test]
    fn parses_experience_curve() {
        let db = ProfessionDb::from_json(FIXTURE).unwrap();

        let mining = db.profession("mining").unwrap();
        let curve = mining.curve.as_ref().unwrap();
        assert_eq!(curve.kind, "polynomial");
        assert_eq!(curve.base_xp, 50);
        assert!((curve.growth_factor - 1.6).abs() < 1e-9);
        assert_eq!(curve.max_level, 99);

        let cooking = db.profession("cooking").unwrap();
        assert!(cooking.curve.is_none());
    }

    fn copper_registry() -> ProfessionRegistry {
        use kbve_proto::kbve::common::v1::ItemAmount;
        use kbve_proto::kbve::profession::v1::{ExperienceCurve, Profession, ProfessionAction};

        let amount = |item_ref: &str, chance| ItemAmount {
            item_ref: item_ref.into(),
            quantity: 1,
            chance,
            ..Default::default()
        };
        ProfessionRegistry {
            professions: vec![Profession {
                r#ref: "mining".into(),
                name: "Mining".into(),
                category: ProfessionCategory::Gathering as i32,
                experience_curve: Some(ExperienceCurve {
                    kind: CurveKind::Polynomial as i32,
                    base_xp: 50,
                    growth_factor: Some(1.6),
                    max_level: 99,
                    ..Default::default()
                }),
                actions: vec![ProfessionAction {
                    r#ref: "gather-copper-ore".into(),
                    required_level: 1,
                    xp_reward: 18,
                    duration_ms: Some(3000),
                    resource_node_ref: Some("copper-vein".into()),
                    tool_refs: vec!["pickaxe".into()],
                    outputs: vec![amount("copper-ore", None), amount("emerald", Some(0.04))],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn a_registry_decodes_as_the_json_reads() {
        use prost::Message;

        let db = ProfessionDb::from_bytes(&copper_registry().encode_to_vec()).unwrap();
        let mining = db.profession("mining").unwrap();
        assert_eq!(mining.category, "gathering");
        let curve = mining.curve.as_ref().unwrap();
        assert_eq!(curve.kind, "polynomial");
        assert!((curve.growth_factor - 1.6).abs() < 1e-6);
        assert_eq!(
            db.gather("copper-ore").unwrap().resource_node_ref,
            "copper-vein"
        );
    }

    #[test]
    fn a_by_product_is_not_what_a_node_is_gathered_for() {
        let db = ProfessionDb::from_proto(&copper_registry());
        assert!(
            db.gather("emerald").is_none(),
            "a 4% emerald was filed as the vein's yield"
        );
    }

    #[test]
    fn a_node_answers_with_its_whole_action() {
        let db = ProfessionDb::from_proto(&copper_registry());
        let vein = db.at_node("copper-vein").unwrap();
        assert_eq!(vein.action_ref, "gather-copper-ore");
        assert_eq!(vein.skill_ref, "mining");
        assert_eq!(vein.tool_refs, ["pickaxe"]);
        assert_eq!(vein.duration_ms, Some(3000));
        assert_eq!(vein.outputs[1].chance, Some(0.04));
        assert!(db.at_node("boulder").is_none());
    }

    #[test]
    fn a_node_is_short_of_its_skill_below_its_level() {
        let db = ProfessionDb::from_proto(&copper_registry());
        assert_eq!(db.short_of("copper-vein", |_| 0), Some(("mining", 1)));
        assert_eq!(
            db.short_of("copper-vein", |skill| u32::from(skill == "mining")),
            None
        );
        assert_eq!(db.short_of("copper-vein", |_| 99), None);
        assert_eq!(db.short_of("boulder", |_| 0), None, "nothing is done to it");
    }

    #[test]
    fn a_by_product_comes_up_only_on_its_chance() {
        let db = ProfessionDb::from_proto(&copper_registry());
        let vein = db.at_node("copper-vein").unwrap();
        assert_eq!(vein.roll(|| 0.5), [("copper-ore", 1)]);
        assert_eq!(vein.roll(|| 0.01), [("copper-ore", 1), ("emerald", 1)]);
    }

    #[test]
    fn empty_db_is_empty() {
        let db = ProfessionDb::from_json(r#"{"professions": []}"#).unwrap();
        assert!(db.is_empty());
    }

    #[test]
    fn validate_skill_refs_ok_when_all_known() {
        let db = ProfessionDb::from_json(FIXTURE).unwrap();
        assert!(db.gather_len() >= 1);
        assert_eq!(db.validate_skill_refs(|r| r == "mining"), Ok(()));
    }

    #[test]
    fn validate_skill_refs_reports_missing() {
        let db = ProfessionDb::from_json(FIXTURE).unwrap();
        assert!(db.gather_len() >= 1);
        assert_eq!(
            db.validate_skill_refs(|_| false),
            Err(vec!["mining".to_string()])
        );
    }
}
