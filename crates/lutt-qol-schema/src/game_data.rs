//! Neutral game constants, GUID helpers, location tables, clothing items, and asset validators.

pub use crate::game_data_tables::ALL_DECORATION_STYLES;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Default Steam AppID for *Light Up The Town*.
pub const STEAM_APP_ID: u32 = 3419910;

/// Maximum coins granted by a single creative grant request.
pub const MAX_GRANT_COINS: u32 = 10_000;

/// Walk-speed multiplier bounds (`1.0x..=2.0x`).
pub const MIN_MOVE_SPEED_PCT: u16 = 100;
pub const MAX_MOVE_SPEED_PCT: u16 = 200;

/// Jump-boost multiplier bounds (`1.0x..=1.5x`).
pub const MIN_JUMP_BOOST_PCT: u16 = 100;
pub const MAX_JUMP_BOOST_PCT: u16 = 150;

#[inline]
pub const fn clamp_grant_coins(amount: u32) -> u32 {
    if amount > MAX_GRANT_COINS {
        MAX_GRANT_COINS
    } else {
        amount
    }
}

#[inline]
pub const fn clamp_move_speed_pct(pct: u16) -> u16 {
    if pct < MIN_MOVE_SPEED_PCT {
        MIN_MOVE_SPEED_PCT
    } else if pct > MAX_MOVE_SPEED_PCT {
        MAX_MOVE_SPEED_PCT
    } else {
        pct
    }
}

#[inline]
pub const fn clamp_jump_boost_pct(pct: u16) -> u16 {
    if pct < MIN_JUMP_BOOST_PCT {
        MIN_JUMP_BOOST_PCT
    } else if pct > MAX_JUMP_BOOST_PCT {
        MAX_JUMP_BOOST_PCT
    } else {
        pct
    }
}

/// 16-byte UE5 `FGuid` stored in raw little-endian memory order (four `u32` words).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub struct Guid(pub [u8; 16]);

impl Guid {
    pub const ZERO: Self = Self([0u8; 16]);

    #[inline]
    pub const fn new(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    #[inline]
    pub fn is_zero(&self) -> bool {
        self.0 == [0u8; 16]
    }

    pub fn to_hex(&self) -> String {
        let mut s = String::with_capacity(32);
        for b in self.0 {
            use std::fmt::Write;
            let _ = write!(&mut s, "{b:02x}");
        }
        s
    }

    pub fn from_hex(hex: &str) -> Option<Self> {
        let clean: String = hex.chars().filter(|c| *c != '-').collect();
        if clean.len() != 32 {
            return None;
        }
        let mut out = [0u8; 16];
        for (i, chunk) in clean.as_bytes().chunks_exact(2).enumerate() {
            let hi = (chunk[0] as char).to_digit(16)? as u8;
            let lo = (chunk[1] as char).to_digit(16)? as u8;
            out[i] = (hi << 4) | lo;
        }
        Some(Self(out))
    }
}

impl fmt::Debug for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Guid({})", self.to_hex())
    }
}

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Deterministic FNV-1a 32-bit hash for compact zone/location identifiers.
#[inline]
pub fn hash_location_id(location_id: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for b in location_id.as_bytes() {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// All 21 verified campaign locations (`LocationId`, `DisplayName`, `SavLevelPrefix`).
pub const CAMPAIGN_LOCATIONS: &[(&str, &str, &str)] = &[
    ("TutHome", "Home", "Tutorial_Home"),
    ("Suburb01", "Yellowwood Dr.", "Suburb01Edit"),
    ("Suburb02", "Sagebrush Ave", "Suburb02"),
    ("Suburb03", "Suburb 03", "Suburb03"),
    ("Suburb04", "Suburb 04", "Suburb04B"),
    ("Suburb05", "Suburb 05", "Suburb05"),
    ("Suburb06", "Meadowlark St.", "Suburb06"),
    ("Midtown", "Mainstreet", "Midtown01"),
    ("Apartment", "Apartments", "Apartment01"),
    ("Public", "Public Buildings", "PublicBuildings01"),
    ("Downtown", "Downtown", "Downtown01B"),
    ("HospitalRadio", "Hospital & Radio", "Hospital_RadioStation"),
    ("LibraryPostOffice", "The Library", "Library"),
    ("Park01", "Bell Park", "Park"),
    ("Park02", "Park 02", "Park02"),
    ("Park03", "The Cottage", "Park03"),
    ("School", "Bellflower Elementary", "School"),
    ("TrainStation", "Train Station", "TrainStation"),
    ("Market", "Market", "Market"),
    ("Market02", "Market 02", "Market02"),
    ("Tower", "Tower", "Tower"),
];

/// Non-map / special streaming levels verified in `DT_LevelLoadConfigs`.
pub const NON_MAP_LOCATIONS: &[&str] = &[
    "Home_Int_MENU",
    "Windmill01",
    "HedgeMaze",
    "MarketPOSTGAME",
    "Credits",
];

pub fn is_known_location(location_id: &str) -> bool {
    CAMPAIGN_LOCATIONS.iter().any(|(id, _, _)| *id == location_id)
        || NON_MAP_LOCATIONS.contains(&location_id)
}

fn has_forbidden_path_chars(path: &str) -> bool {
    path.is_empty()
        || path.contains("..")
        || path.contains('\\')
        || path.chars().any(char::is_control)
}

/// All 36 verified shipping clothing items `(asset_path, section)` (`Body = 0`, `Neck = 1`, `Head = 2`).
pub const ALL_CLOTHING_ITEM_PATHS: &[(&str, u8)] = &[
    ("/Game/Blueprints/Clothing/ClothingItems/Body/0Default/CI_Body_DEFAULT.CI_Body_DEFAULT", 0),
    ("/Game/Blueprints/Clothing/ClothingItems/Body/CharacterOutfits/Dolly/CL_Overalls.CL_Overalls", 0),
    ("/Game/Blueprints/Clothing/ClothingItems/Body/CharacterOutfits/Firefighter/CL_Firefighter.CL_Firefighter", 0),
    ("/Game/Blueprints/Clothing/ClothingItems/Body/ChristmasTree/CL_Body_ChristmasTreeSuit.CL_Body_ChristmasTreeSuit", 0),
    ("/Game/Blueprints/Clothing/ClothingItems/Body/Default_SweaterVersion/CL_DefaultCoatSweaterVersion.CL_DefaultCoatSweaterVersion", 0),
    ("/Game/Blueprints/Clothing/ClothingItems/Body/ElfSuit/PDA_CL_ElfSuit.PDA_CL_ElfSuit", 0),
    ("/Game/Blueprints/Clothing/ClothingItems/Body/SantaSuit/PDA_CL_SantaSuit.PDA_CL_SantaSuit", 0),
    ("/Game/Blueprints/Clothing/ClothingItems/Body/Sweater1/CI_Body_Sweater_Flowers1.CI_Body_Sweater_Flowers1", 0),
    ("/Game/Blueprints/Clothing/ClothingItems/Body/Sweater2/CI_Body_Sweater_Flowers2.CI_Body_Sweater_Flowers2", 0),
    ("/Game/Blueprints/Clothing/ClothingItems/Body/Sweater3/CI_Body_Sweater_Striped.CI_Body_Sweater_Striped", 0),
    ("/Game/Blueprints/Clothing/ClothingItems/Body/Sweater4/CI_Body_Sweater_Christmas.CI_Body_Sweater_Christmas", 0),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/0Default/CI_Head_DEFAULT.CI_Head_DEFAULT", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/3DGlasses/CL_3DGlasses.CL_3DGlasses", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/Beanie/CL_Beanie.CL_Beanie", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/EarMuffs/CL_EarMuffs.CL_EarMuffs", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/GrouchoGlasses/CL_GrouchoGlasses.CL_GrouchoGlasses", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/Headphones/CL_Headphones.CL_Headphones", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/MotorcycleHelmet/CI_Head_MotorcycleHelmet.CI_Head_MotorcycleHelmet", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/PropellerHat/CL_PropellerHat.CL_PropellerHat", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/Reindeer/CL_Reindeer.CL_Reindeer", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/SantaHat/CL_Hat_Santa.CL_Hat_Santa", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/ScottHat/CL_ScottHat.CL_ScottHat", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/SkiMask1/CI_Head_SkiMask1.CI_Head_SkiMask1", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/Sunglasses/CL_Sunglasses.CL_Sunglasses", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Head/WizardHat/CL_WizardHat.CL_WizardHat", 2),
    ("/Game/Blueprints/Clothing/ClothingItems/Neck/0Default/CI_Neck_DEFAULT.CI_Neck_DEFAULT", 1),
    ("/Game/Blueprints/Clothing/ClothingItems/Neck/Bowtie/CL_Bowtie.CL_Bowtie", 1),
    ("/Game/Blueprints/Clothing/ClothingItems/Neck/CandycaneNecklace/CL_CandycaneNecklace.CL_CandycaneNecklace", 1),
    ("/Game/Blueprints/Clothing/ClothingItems/Neck/ChristmasCollar/CL_ChristmasCollar.CL_ChristmasCollar", 1),
    ("/Game/Blueprints/Clothing/ClothingItems/Neck/ElfCollar/CL_ElfCollar.CL_ElfCollar", 1),
    ("/Game/Blueprints/Clothing/ClothingItems/Neck/LightNecklace/CL_LightNecklace.CL_LightNecklace", 1),
    ("/Game/Blueprints/Clothing/ClothingItems/Neck/OrnamentNecklace/CL_OrnamentNecklace.CL_OrnamentNecklace", 1),
    ("/Game/Blueprints/Clothing/ClothingItems/Neck/Scarf01/CI_Neck_Scarf01.CI_Neck_Scarf01", 1),
    ("/Game/Blueprints/Clothing/ClothingItems/Neck/Scarf02/CI_Neck_Scarf02.CI_Neck_Scarf02", 1),
    ("/Game/Blueprints/Clothing/ClothingItems/Neck/Scarf03/CL_Scarf03.CL_Scarf03", 1),
    ("/Game/Blueprints/Clothing/ClothingItems/Neck/Scarf04/CL_Scarf04.CL_Scarf04", 1),
];

/// Validates a clothing asset path (`CL_*`, `CI_*`, and `PDA_CL_*`).
pub fn is_valid_clothing_asset_path(path: &str) -> bool {
    if has_forbidden_path_chars(path) {
        return false;
    }
    if !path.starts_with("/Game/Blueprints/Clothing/ClothingItems/") {
        return false;
    }
    let asset = path.rsplit('/').next().unwrap_or("");
    let stem = asset.split('.').next().unwrap_or("");
    stem.strip_prefix("CL_").is_some_and(|rest| !rest.is_empty())
        || stem.strip_prefix("CI_").is_some_and(|rest| !rest.is_empty())
        || stem
            .strip_prefix("PDA_CL_")
            .is_some_and(|rest| !rest.is_empty())
}

/// Validates a decoration style (`DS_*`) asset path across all 66 shipping styles.
pub fn is_valid_decoration_style_path(path: &str) -> bool {
    if has_forbidden_path_chars(path) {
        return false;
    }
    const ALLOWED_PREFIXES: &[&str] = &[
        "/Game/Blueprints/DecorationData/",
        "/Game/Blueprints/Decorations/",
        "/Game/Blueprints/Cables/",
        "/Game/Meshes/Decorations/",
    ];
    if !ALLOWED_PREFIXES.iter().any(|p| path.starts_with(p)) {
        return false;
    }
    let asset = path.rsplit('/').next().unwrap_or("");
    let stem = asset.split('.').next().unwrap_or("");
    stem.strip_prefix("DS_").is_some_and(|rest| !rest.is_empty())
}

/// Validates a decoration actor class path (`BP_Decoration*` or `BP_Dec_*`).
pub fn is_valid_decoration_class_path(path: &str) -> bool {
    if has_forbidden_path_chars(path) {
        return false;
    }
    const ALLOWED_PREFIXES: &[&str] = &[
        "/Game/Blueprints/Cables/",
        "/Game/Blueprints/Decorations/",
        "/Game/Blueprints/DecorationData/",
        "/Game/Meshes/Decorations/",
    ];
    if !ALLOWED_PREFIXES.iter().any(|p| path.starts_with(p)) {
        return false;
    }
    let asset = path.rsplit('/').next().unwrap_or("");
    let stem = asset.split('.').next().unwrap_or("");
    stem.strip_prefix("BP_Decoration")
        .is_some_and(|rest| !rest.is_empty() && rest != "_")
        || stem
            .strip_prefix("BP_Dec_")
            .is_some_and(|rest| !rest.is_empty())
}

/// Verified story LevelSequences and opening Bink movie cutscene prefixes.
pub const STORY_CUTSCENE_NAMES: &[&str] = &[
    "LS_01a_ArrivingHome",
    "LS_01b_BarnScene",
    "LS_01_CamMoveFromBarn",
    "LS_01_ReturnCamToPlayer",
    "LS_HomeTutEnd",
    "LS_Suburb01Intro",
    "LS_EmileMeet",
    "LS_Market_EmileStandInteraction",
    "LS_PowersOut",
    "LS_TreeDecorateStart",
    "LS_StormHome",
    "LS_Tower",
    "LS_Market02_Intro",
    "LS_TowerIntro",
    "Lutt_OpeningDrive_v03",
    "Lutt_OpeningDrive_v04",
    "FMS_OpeningDrive_Bnk",
];

/// Ambient sequences that must never lock input or trigger cutscene skipping.
pub const AMBIENT_BP_SEQUENCES: &[&str] = &[
    "Sequence_Bathroom",
    "Sequence_Sledding",
    "Skating01",
];

/// Returns true when a sequence name/path is a real story cutscene eligible for skip controls.
pub fn is_story_cutscene_allowed(seq_name_or_path: &str) -> bool {
    if seq_name_or_path.chars().any(char::is_control) {
        return false;
    }
    let trimmed = seq_name_or_path.trim();
    if has_forbidden_path_chars(trimmed) {
        return false;
    }
    if trimmed.contains('/') && !trimmed.starts_with("/Game/") {
        return false;
    }
    if trimmed.contains("/BPSequences/") {
        return false;
    }
    let leaf = trimmed
        .rsplit('/')
        .next()
        .unwrap_or(trimmed)
        .split('.')
        .next()
        .unwrap_or(trimmed);

    let lower = trimmed.to_ascii_lowercase();
    if leaf.starts_with("LS_Inactive")
        || leaf.starts_with("CinemaLoop_")
        || leaf.starts_with("Seq_Snoring")
        || leaf == "LS_MainMenu_Continue"
        || leaf == "LS_StoryCutscene"
        || leaf == "LS_Unknown"
        || lower.contains("nora")
        || lower.contains("bellflower")
        || AMBIENT_BP_SEQUENCES.contains(&leaf)
    {
        return false;
    }

    STORY_CUTSCENE_NAMES.contains(&leaf)
        || leaf.strip_prefix("LS_").is_some_and(|rest| !rest.is_empty())
        || leaf.strip_suffix("_Bnk").is_some_and(|rest| !rest.is_empty())
}
