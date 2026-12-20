//! Tolerant models over the documented `__NEXT_DATA__` + captured response shapes.
//!
//! The site proxies Roblox's namespaces, and the capture in `docs/hexium.md` only
//! pins down part of the surface. Everything here therefore parses defensively:
//! unknown fields are ignored, numbers may arrive as strings, and each bundle
//! (profile, games, catalog…) is assembled from whichever calls actually answered.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

pub fn str_at(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

pub fn num_at(value: &Value, key: &str) -> u64 {
    match value.get(key) {
        Some(Value::Number(number)) => number.as_u64().unwrap_or(0),
        Some(Value::String(text)) => text.parse().unwrap_or(0),
        _ => 0,
    }
}

pub fn opt_num_at(value: &Value, key: &str) -> Option<u64> {
    match value.get(key) {
        Some(Value::Number(number)) => number.as_u64(),
        Some(Value::String(text)) => text.parse().ok(),
        _ => None,
    }
}

pub fn bool_at(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

pub fn arr_at<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// First array found under any of `keys`, or the root array itself.
pub fn first_array<'a>(value: &'a Value, keys: &[&str]) -> &'a [Value] {
    for key in keys {
        if let Some(items) = value.get(*key).and_then(Value::as_array) {
            return items.as_slice();
        }
    }
    value.as_array().map(Vec::as_slice).unwrap_or(&[])
}

pub fn flat_object(value: Option<&Value>) -> Vec<(String, String)> {
    let Some(Value::Object(map)) = value else {
        return Vec::new();
    };
    map.iter()
        .filter_map(|(key, value)| match value {
            Value::Number(number) => Some((key.clone(), number.to_string())),
            Value::String(text) => Some((key.clone(), text.clone())),
            Value::Bool(flag) => Some((key.clone(), flag.to_string())),
            _ => None,
        })
        .collect()
}

fn optional_text(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// Roblox's numeric asset type ids, as the catalog details endpoint returns them.
pub fn asset_type_name(id: u64) -> Option<&'static str> {
    Some(match id {
        1 => "Image",
        2 => "T-Shirt",
        3 => "Audio",
        4 => "Mesh",
        5 => "Lua",
        8 => "Hat",
        9 => "Place",
        10 => "Model",
        11 => "Shirt",
        12 => "Pants",
        13 => "Decal",
        17 => "Head",
        18 => "Face",
        19 => "Gear",
        21 => "Badge",
        24 => "Animation",
        27 => "Torso",
        28 => "Right Arm",
        29 => "Left Arm",
        30 => "Left Leg",
        31 => "Right Leg",
        32 => "Package",
        34 => "Game Pass",
        38 => "Plugin",
        40 => "Mesh Part",
        41 => "Hair Accessory",
        42 => "Face Accessory",
        43 => "Neck Accessory",
        44 => "Shoulder Accessory",
        45 => "Front Accessory",
        46 => "Back Accessory",
        47 => "Waist Accessory",
        48 => "Climb Animation",
        49 => "Death Animation",
        50 => "Fall Animation",
        51 => "Idle Animation",
        52 => "Jump Animation",
        53 => "Run Animation",
        54 => "Swim Animation",
        55 => "Walk Animation",
        56 => "Pose Animation",
        61 => "Emote Animation",
        62 => "Video",
        _ => return None,
    })
}

/// The reverse of [`asset_type_name`]: `"Hat"` -> 8. Ignores case and spaces, so
/// `"HairAccessory"` and `"Hair Accessory"` both match.
pub fn asset_type_id(name: &str) -> Option<u64> {
    let plain = |text: &str| -> String {
        text.chars()
            .filter(|character| character.is_ascii_alphanumeric())
            .map(|character| character.to_ascii_lowercase())
            .collect()
    };
    let wanted = plain(name);
    if wanted.is_empty() {
        return None;
    }
    (1..=62).find(|id| asset_type_name(*id).is_some_and(|known| plain(known) == wanted))
}

/// The numeric asset type. `assetType` can be a number, a numeric string or
/// `{ id, name }`; the classic inventory list puts `AssetType` at the top. When
/// only a name is there, it is looked up. Zero when nothing matches.
pub fn asset_type_id_of(value: &Value) -> u64 {
    let direct = match value.get("assetType") {
        Some(Value::Number(number)) => number.as_u64().unwrap_or(0),
        Some(Value::String(text)) => text.trim().parse::<u64>().unwrap_or(0),
        Some(object @ Value::Object(_)) => opt_num_at(object, "id").unwrap_or(0),
        _ => 0,
    };
    if direct != 0 {
        return direct;
    }
    if let Some(id) = opt_num_at(value, "assetTypeId").or_else(|| opt_num_at(value, "AssetType")) {
        return id;
    }
    asset_type_id(&asset_type_of(value)).unwrap_or(0)
}

/// `assetType` arrives as a number (catalog), a string (avatar) or `{ id, name }`.
pub fn asset_type_of(value: &Value) -> String {
    let by_id = |id: Option<u64>| match id {
        Some(id) => asset_type_name(id)
            .map(str::to_string)
            .unwrap_or_else(|| format!("Type {id}")),
        None => String::new(),
    };
    match value.get("assetType") {
        Some(Value::String(text)) => match text.parse::<u64>() {
            Ok(id) => by_id(Some(id)),
            Err(_) => text.clone(),
        },
        Some(Value::Number(number)) => by_id(number.as_u64()),
        Some(object @ Value::Object(_)) => {
            let name = str_at(object, "name");
            if name.is_empty() {
                by_id(opt_num_at(object, "id"))
            } else {
                name
            }
        }
        _ => String::new(),
    }
}

/// `/catalog/{id}/{slug}` and `/games/{id}/{slug}` want a lowercase slug.
pub fn slug(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut dash = false;
    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            out.push(character.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

#[derive(Debug, Clone, Default)]
pub struct AuthUser {
    pub id: u64,
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub is_staff: bool,
    pub is_admin: bool,
    pub is_verified: bool,
    pub has_verified_badge: bool,
    pub has_admin_badge: bool,
}

impl AuthUser {
    pub fn from_value(value: &Value) -> Self {
        let name = str_at(value, "name");
        let display_name = optional_text(value, &["displayName"]).unwrap_or_else(|| name.clone());
        Self {
            id: num_at(value, "id"),
            name,
            display_name,
            description: str_at(value, "description"),
            is_staff: bool_at(value, "isStaff") || bool_at(value, "hasStaffBadge"),
            is_admin: bool_at(value, "isAdmin") || bool_at(value, "hasAdminBadge"),
            is_verified: bool_at(value, "isVerified") || bool_at(value, "hasVerifiedBadge"),
            has_verified_badge: bool_at(value, "hasVerifiedBadge"),
            has_admin_badge: bool_at(value, "hasAdminBadge"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Currency {
    pub robux: i64,
    pub tix: i64,
}

impl Currency {
    pub fn from_value(value: &Value) -> Self {
        let robux = opt_num_at(value, "robux")
            .or_else(|| opt_num_at(value, "robuxBalance"))
            .unwrap_or(0);
        let tix = opt_num_at(value, "tix")
            .or_else(|| opt_num_at(value, "tickets"))
            .or_else(|| opt_num_at(value, "ticketBalance"))
            .unwrap_or(0);
        Self {
            robux: robux as i64,
            tix: tix as i64,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Counts {
    pub unread: u64,
    pub friend_requests: u64,
    pub trades: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Session {
    pub user: AuthUser,
    pub currency: Currency,
    pub counts: Counts,
    pub headshot: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct UserProfile {
    pub id: u64,
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub created: String,
    pub is_banned: bool,
    pub post_count: u64,
    pub is_verified: bool,
    pub has_verified_badge: bool,
    pub has_admin_badge: bool,
}

impl UserProfile {
    pub fn from_value(value: &Value) -> Self {
        let name = str_at(value, "name");
        let display_name = optional_text(value, &["displayName"]).unwrap_or_else(|| name.clone());
        Self {
            id: num_at(value, "id"),
            name,
            display_name,
            description: str_at(value, "description"),
            created: str_at(value, "created"),
            is_banned: bool_at(value, "isBanned"),
            post_count: num_at(value, "postCount"),
            is_verified: bool_at(value, "isVerified"),
            has_verified_badge: bool_at(value, "hasVerifiedBadge"),
            has_admin_badge: bool_at(value, "hasAdminBadge"),
        }
    }
}

fn presence_number(value: &Value) -> i64 {
    match value.get("presenceType") {
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0),
        Some(Value::String(text)) => match text.to_ascii_lowercase().as_str() {
            "online" => 1,
            "ingame" | "in-game" | "ingames" => 2,
            "instudio" | "in-studio" => 3,
            other => other.parse().unwrap_or(0),
        },
        _ => 0,
    }
}

/// The friends list often says `isOnline` while leaving `presenceType` at 0, so the
/// flag decides between "Online" and "Offline" when there is no finer state.
pub fn presence_label(presence: i64, is_online: bool) -> &'static str {
    match presence {
        1 => "Online",
        0 if is_online => "Online",
        2 => "In game",
        3 => "In Studio",
        _ => "Offline",
    }
}

#[derive(Debug, Clone, Default)]
pub struct Friend {
    pub id: u64,
    pub name: String,
    pub display_name: String,
    pub is_online: bool,
    pub presence: i64,
    pub location: String,
    /// The place they are playing, from presence (only while in a game).
    pub place_id: Option<u64>,
}

impl Friend {
    pub fn from_value(value: &Value) -> Self {
        let presence = presence_number(value);
        let name = str_at(value, "name");
        let display_name = optional_text(value, &["displayName"]).unwrap_or_else(|| name.clone());
        Self {
            id: num_at(value, "id"),
            name,
            display_name,
            is_online: bool_at(value, "isOnline") || presence > 0,
            presence,
            location: str_at(value, "lastLocation"),
            place_id: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Game {
    pub id: u64,
    pub place_id: Option<u64>,
    pub name: String,
    pub creator: String,
    pub playing: u64,
    pub visits: u64,
    pub votes_up: u64,
    pub votes_down: u64,
    pub description: String,
    pub icon_url: Option<String>,
}

impl Game {
    pub fn from_value(value: &Value) -> Self {
        let place_id = opt_num_at(value, "placeId")
            .or_else(|| opt_num_at(value, "rootPlaceId"))
            .or_else(|| {
                value
                    .get("rootPlace")
                    .and_then(|root| root.get("id"))
                    .and_then(Value::as_u64)
            });
        let id = opt_num_at(value, "universeId")
            .or_else(|| {
                value
                    .get("universe")
                    .and_then(|universe| universe.get("id"))
                    .and_then(Value::as_u64)
            })
            .or_else(|| opt_num_at(value, "id"))
            .unwrap_or(0);
        let creator = value
            .get("creator")
            .and_then(|creator| creator.get("name"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| str_at(value, "creatorName"));
        Self {
            id,
            place_id,
            name: str_at(value, "name"),
            creator,
            playing: num_at(value, "playerCount").max(num_at(value, "playing")),
            visits: num_at(value, "placeVisits")
                .max(num_at(value, "visits"))
                .max(num_at(value, "visitCount")),
            votes_up: num_at(value, "votesUp").max(num_at(value, "totalUpVotes")),
            votes_down: num_at(value, "votesDown").max(num_at(value, "totalDownVotes")),
            description: optional_text(value, &["description", "gameDescription"])
                .unwrap_or_default(),
            icon_url: optional_text(value, &["thumbUrl", "imageUrl", "thumbnailUrl", "iconUrl"]),
        }
    }

    /// Route shape used by the site: `/games/[assetId]/[name]`.
    pub fn site_path(&self) -> String {
        let id = self.place_id.unwrap_or(self.id);
        format!("/games/{}/{}", id, slug(&self.name))
    }
}

#[derive(Debug, Clone, Default)]
pub struct CatalogItem {
    pub id: u64,
    pub item_type: String,
    pub name: String,
    pub price: Option<i64>,
    pub price_tix: Option<i64>,
    pub creator: String,
    pub asset_type: String,
    pub off_sale: bool,
    pub description: String,
    /// `Limited` or `LimitedUnique`.
    pub limited: bool,
    pub unique: bool,
    /// Cheapest reseller (`lowestPrice`).
    pub resale_price: Option<i64>,
    /// No longer sold by its creator; only resellers sell it.
    pub resold: bool,
}

impl CatalogItem {
    pub fn from_value(value: &Value) -> Self {
        let restrictions: Vec<&str> = arr_at(value, "itemRestrictions")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let unique = restrictions.contains(&"LimitedUnique") || bool_at(value, "isLimitedUnique");
        let limited = unique || restrictions.contains(&"Limited") || bool_at(value, "isLimited");
        let for_sale = value.get("isForSale").and_then(Value::as_bool);
        let resale_price = opt_num_at(value, "lowestPrice")
            .or_else(|| opt_num_at(value, "lowestResalePrice"))
            .map(|price| price as i64);
        // A limited the creator no longer sells keeps its original `price`; what it
        // costs now is the cheapest reseller, as on the site (`isResellableAsset`).
        let resold = limited && for_sale != Some(true);
        let price = if resold {
            None
        } else {
            opt_num_at(value, "price")
                .map(|price| price as i64)
                .or(resale_price)
        };
        let asset_type = asset_type_of(value);
        let off_sale = !limited
            && (bool_at(value, "isOffSale")
                || str_at(value, "priceStatus").eq_ignore_ascii_case("off sale")
                || for_sale == Some(false));
        Self {
            id: opt_num_at(value, "id")
                .or_else(|| opt_num_at(value, "assetId"))
                .unwrap_or(0),
            item_type: str_at(value, "itemType"),
            name: str_at(value, "name"),
            price,
            price_tix: opt_num_at(value, "priceTickets").map(|price| price as i64),
            creator: str_at(value, "creatorName"),
            asset_type,
            off_sale,
            description: str_at(value, "description"),
            limited,
            unique,
            resale_price,
            resold,
        }
    }

    /// "LIMITED" / "LIMITED U" for the tag, if it is one.
    pub fn limited_tag(&self) -> Option<&'static str> {
        match (self.limited, self.unique) {
            (_, true) => Some("LIMITED U"),
            (true, false) => Some("LIMITED"),
            _ => None,
        }
    }

    pub fn site_path(&self) -> String {
        format!("/catalog/{}/{}", self.id, slug(&self.name))
    }
}

#[derive(Debug, Clone, Default)]
pub struct UserGroup {
    pub id: u64,
    pub name: String,
    pub role: String,
    pub member_count: u64,
    pub is_primary: bool,
}

impl UserGroup {
    pub fn from_value(value: &Value) -> Self {
        let group = value.get("group").cloned().unwrap_or(Value::Null);
        let role = value.get("role").cloned().unwrap_or(Value::Null);
        Self {
            id: num_at(&group, "id").max(num_at(value, "id")),
            name: str_at(&group, "name"),
            role: str_at(&role, "name"),
            member_count: num_at(&group, "memberCount"),
            is_primary: bool_at(value, "isPrimary"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct GroupInfo {
    pub id: u64,
    pub name: String,
    pub description: String,
    pub member_count: u64,
    pub owner: String,
    pub is_verified: bool,
}

impl GroupInfo {
    pub fn from_value(value: &Value) -> Self {
        let owner = value
            .get("owner")
            .and_then(|owner| owner.get("name"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| str_at(value, "ownerName"));
        Self {
            id: num_at(value, "id"),
            name: str_at(value, "name"),
            description: str_at(value, "description"),
            member_count: num_at(value, "memberCount"),
            owner,
            is_verified: bool_at(value, "hasVerifiedBadge"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct WallPost {
    pub id: u64,
    pub body: String,
    pub poster: String,
    pub poster_id: u64,
    pub created: String,
}

impl WallPost {
    pub fn from_value(value: &Value) -> Self {
        // This site nests the person one level down: `poster.user.{userId, username}`.
        let empty = Value::Null;
        let poster = value.get("poster").unwrap_or(&empty);
        let person = poster.get("user").unwrap_or(poster);
        let name = optional_text(person, &["displayName", "username", "name"])
            .unwrap_or_else(|| str_at(value, "posterName"));
        Self {
            id: num_at(value, "id"),
            body: str_at(value, "body").replace("<br>", "\n"),
            poster: name,
            poster_id: opt_num_at(person, "userId")
                .or_else(|| opt_num_at(person, "id"))
                .or_else(|| opt_num_at(value, "posterId"))
                .unwrap_or(0),
            created: str_at(value, "created"),
        }
    }
}

#[cfg(test)]
mod wall_tests {
    use super::*;

    /// The live shape (values made up).
    #[test]
    fn poster_is_nested_under_user() {
        let value: Value = serde_json::from_str(
            r#"{"id":1,"body":"hi","created":"2026-11-16T00:00:00Z",
                "poster":{"user":{"buildersClubMembershipType":"None","userId":42,"username":"someone","displayName":"Someone","isVerified":false}}}"#,
        )
        .unwrap();
        let post = WallPost::from_value(&value);
        assert_eq!((post.poster.as_str(), post.poster_id), ("Someone", 42));
    }
}

#[derive(Debug, Clone, Default)]
pub struct Badge {
    pub id: u64,
    pub name: String,
    pub description: String,
}

impl Badge {
    pub fn from_value(value: &Value) -> Self {
        Self {
            id: num_at(value, "id"),
            name: str_at(value, "name"),
            description: str_at(value, "description"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct WornAsset {
    pub id: u64,
    pub name: String,
    pub asset_type: String,
    /// The numeric type (`Hat` is 8); zero when the answer gave nothing usable.
    pub type_id: u64,
}

impl WornAsset {
    pub fn from_value(value: &Value) -> Self {
        let type_id = asset_type_id_of(value);
        let named = asset_type_of(value);
        let asset_type = if named.is_empty() {
            asset_type_name(type_id).unwrap_or_default().to_string()
        } else {
            named
        };
        Self {
            id: num_at(value, "id"),
            name: str_at(value, "name"),
            asset_type,
            type_id,
        }
    }
}

/// One of your own items, from the wardrobe list (`/users/inventory/list-json`).
#[derive(Debug, Clone, Default)]
pub struct OwnedItem {
    pub id: u64,
    pub name: String,
    pub asset_type: String,
    pub type_id: u64,
}

impl OwnedItem {
    /// One entry of `Data.Items`: `{ Item: { AssetId, Name, AssetType } }`, or the
    /// item itself when it is not nested.
    pub fn from_value(value: &Value) -> Self {
        let item = value.get("Item").unwrap_or(value);
        let type_id = asset_type_id_of(item);
        let named = asset_type_of(item);
        let asset_type = if named.is_empty() {
            asset_type_name(type_id).unwrap_or_default().to_string()
        } else {
            named
        };
        Self {
            id: opt_num_at(item, "AssetId")
                .or_else(|| opt_num_at(item, "assetId"))
                .or_else(|| opt_num_at(item, "id"))
                .unwrap_or(0),
            name: optional_text(item, &["Name", "name"]).unwrap_or_default(),
            asset_type,
            type_id,
        }
    }

    /// The same item as a worn asset, to compare against what is on now.
    pub fn worn(&self) -> WornAsset {
        WornAsset {
            id: self.id,
            name: self.name.clone(),
            asset_type: self.asset_type.clone(),
            type_id: self.type_id,
        }
    }
}

/// One page of the wardrobe: your owned items of one kind.
#[derive(Debug, Clone, Default)]
pub struct WearPage {
    pub items: Vec<OwnedItem>,
    /// Asset id -> thumbnail.
    pub icons: HashMap<u64, String>,
    /// Cursor for the next page; None when this is the last one.
    pub next: Option<String>,
}

/// The classic inventory list the site's avatar page reads:
/// `{ Data: { Items: [{ Item: { AssetId, Name, AssetType } }], nextPageCursor } }`.
pub fn wear_page(value: &Value) -> WearPage {
    let data = value.get("Data").or_else(|| value.get("data")).unwrap_or(value);
    let items = first_array(data, &["Items", "items"])
        .iter()
        .map(OwnedItem::from_value)
        .filter(|item| item.id != 0)
        .collect();
    let next = match data.get("nextPageCursor") {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    };
    WearPage {
        items,
        icons: HashMap::new(),
        next,
    }
}

/// The kinds the site counts as accessories: hats, hair and the six slots.
const ACCESSORY_TYPES: [u64; 8] = [8, 41, 42, 43, 44, 45, 46, 47];
/// Kinds only one of which can be worn; a new one replaces the old one.
const ONE_AT_A_TIME: [u64; 19] = [
    2, 11, 12, 17, 18, 19, 27, 28, 29, 30, 31, 32, 50, 51, 52, 53, 54, 55, 79,
];

/// The site's rules for wearing one more item, copied from its avatar page's
/// `AddAsset`: returns the new worn list and the names of the items that come off
/// to make room. At most 3 hair, 8 other accessories and 8 emotes; one of every
/// other slot (shirt, body part, animation…). A package brings its own body parts.
pub fn wear_item(
    worn: &[WornAsset],
    item: &WornAsset,
) -> Result<(Vec<WornAsset>, Vec<String>), String> {
    if worn.iter().any(|asset| asset.id == item.id) {
        return Ok((worn.to_vec(), Vec::new()));
    }
    let type_id = item.type_id;
    let mut off: Vec<WornAsset> = Vec::new();
    if type_id == 32 {
        off = worn
            .iter()
            .filter(|asset| matches!(asset.type_id, 32 | 17 | 18 | 27 | 28 | 29 | 30 | 31 | 79))
            .cloned()
            .collect();
    } else if type_id == 41 {
        let hair: Vec<WornAsset> = worn
            .iter()
            .filter(|asset| asset.type_id == 41)
            .cloned()
            .collect();
        if hair.len() >= 3 {
            off.push(hair[0].clone());
        }
    } else if ACCESSORY_TYPES.contains(&type_id) {
        // Hair does not count toward the eight.
        let others: Vec<&WornAsset> = worn
            .iter()
            .filter(|asset| ACCESSORY_TYPES.contains(&asset.type_id) && asset.type_id != 41)
            .collect();
        if others.len() >= 8 {
            off.push(others[0].clone());
        }
    } else if type_id == 17 || type_id == 79 {
        off = worn
            .iter()
            .filter(|asset| asset.type_id == 17 || asset.type_id == 79)
            .cloned()
            .collect();
    } else if ONE_AT_A_TIME.contains(&type_id) {
        off = worn
            .iter()
            .filter(|asset| asset.type_id == type_id)
            .cloned()
            .collect();
    } else if type_id == 61 {
        let emotes = worn.iter().filter(|asset| asset.type_id == 61).count();
        if emotes >= 8 {
            return Err("You can wear 8 emotes at most. Take one off first.".to_string());
        }
    }
    let mut next: Vec<WornAsset> = worn
        .iter()
        .filter(|asset| !off.iter().any(|removed| removed.id == asset.id))
        .cloned()
        .collect();
    let names = off.iter().map(|asset| asset.name.clone()).collect();
    next.push(item.clone());
    Ok((next, names))
}

/// One accessory's saved adjustment: where it sits on the body, how it is turned
/// and how big it is. The site calls this accessory adjustment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccessoryAdjustment {
    pub asset_id: u64,
    /// Studs, -0.5 to 0.5 on each axis.
    pub position: [f64; 3],
    /// Degrees, -45 to 45 (25 on x for a front or back accessory).
    pub rotation: [f64; 3],
    /// Size multiplier, 0.75 to 1.2; the site keeps all three axes equal (1 = normal).
    pub scale: [f64; 3],
}

impl Default for AccessoryAdjustment {
    fn default() -> Self {
        Self {
            asset_id: 0,
            position: [0.0; 3],
            rotation: [0.0; 3],
            scale: [1.0; 3],
        }
    }
}

impl AccessoryAdjustment {
    pub fn from_value(value: &Value) -> Self {
        Self {
            asset_id: opt_num_at(value, "assetId")
                .or_else(|| opt_num_at(value, "id"))
                .unwrap_or(0),
            position: triple(value.get("position"), 0.0),
            rotation: triple(value.get("rotation"), 0.0),
            scale: triple(value.get("scale"), 1.0),
        }
    }
}

/// `{x, y, z}`, or a three-number list, whichever the site sent.
fn triple(value: Option<&Value>, default: f64) -> [f64; 3] {
    let read = |entry: Option<&Value>| {
        entry
            .and_then(|entry| {
                entry
                    .as_f64()
                    .or_else(|| entry.as_str().and_then(|text| text.trim().parse().ok()))
            })
            .unwrap_or(default)
    };
    let Some(value) = value else {
        return [default; 3];
    };
    if let Some(list) = value.as_array() {
        return [read(list.first()), read(list.get(1)), read(list.get(2))];
    }
    [
        read(value.get("x")),
        read(value.get("y")),
        read(value.get("z")),
    ]
}

#[derive(Debug, Clone, Default)]
pub struct AvatarData {
    pub avatar_type: String,
    pub assets: Vec<WornAsset>,
    pub scales: Vec<(String, String)>,
    pub body_colors: Vec<(String, String)>,
}

impl AvatarData {
    pub fn from_value(value: &Value) -> Self {
        Self {
            avatar_type: str_at(value, "playerAvatarType"),
            assets: first_array(value, &["assets"])
                .iter()
                .map(WornAsset::from_value)
                .collect(),
            scales: flat_object(value.get("scales")),
            body_colors: flat_object(value.get("bodyColors")),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Collectible {
    pub id: u64,
    /// This copy. Resale prices are set per copy, not per item.
    pub user_asset_id: u64,
    pub name: String,
    pub asset_type: String,
    pub serial: Option<u64>,
    /// Recent average price.
    pub rap: u64,
}

impl Collectible {
    pub fn from_value(value: &Value) -> Self {
        Self {
            id: opt_num_at(value, "assetId")
                .or_else(|| opt_num_at(value, "id"))
                .unwrap_or(0),
            user_asset_id: num_at(value, "userAssetId"),
            name: str_at(value, "name"),
            // Despite its name, the collectibles list's `assetTypeId` holds the type
            // name ("Hat", "HairAccessory"); a number is mapped just in case.
            asset_type: {
                let named = asset_type_of(value);
                if !named.is_empty() {
                    named
                } else {
                    let raw = str_at(value, "assetTypeId");
                    match raw.parse::<u64>() {
                        Ok(id) => asset_type_name(id).map(str::to_string).unwrap_or_default(),
                        Err(_) => spaced_words(&raw),
                    }
                }
            },
            serial: opt_num_at(value, "serialNumber"),
            rap: num_at(value, "recentAveragePrice"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct EventItem {
    pub title: String,
    pub description: String,
    pub url: Option<String>,
}

impl EventItem {
    pub fn from_value(value: &Value) -> Self {
        Self {
            title: optional_text(value, &["title", "name", "heading"]).unwrap_or_default(),
            description: optional_text(value, &["description", "text", "body"]).unwrap_or_default(),
            url: optional_text(value, &["url", "link", "href"]),
        }
    }
}

// ---------------------------------------------------------------------------
// Bundles: one message per screen instead of one per request.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct FriendsBundle {
    pub friends: Vec<Friend>,
    pub icons: HashMap<u64, String>,
}

#[derive(Debug, Clone, Default)]
pub struct GamesBundle {
    pub games: Vec<Game>,
    pub icons: HashMap<u64, String>,
}

#[derive(Debug, Clone, Default)]
pub struct CatalogBundle {
    pub items: Vec<CatalogItem>,
    pub icons: HashMap<u64, String>,
    /// Cursor for the next page, when the search endpoint offered one.
    pub next: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct AvatarBundle {
    pub data: AvatarData,
    pub icons: HashMap<u64, String>,
    pub render: Option<String>,
    /// BrickColor id -> its swatch, from the site's own avatar rules.
    pub palette: HashMap<u64, PaletteColour>,
    /// Accessory adjustments the site has saved for you (empty when there are none).
    pub adjustments: Vec<AccessoryAdjustment>,
}

/// The saved adjustments from `avatar/v1/avatar/accessory-adjustments`: an
/// `adjustments` list, a bare list, or a map keyed by asset id.
pub fn accessory_adjustments(value: &Value) -> Vec<AccessoryAdjustment> {
    let entries = first_array(value, &["adjustments", "data", "items"]);
    if !entries.is_empty() {
        return entries
            .iter()
            .map(AccessoryAdjustment::from_value)
            .filter(|adjustment| adjustment.asset_id != 0)
            .collect();
    }
    if let Value::Object(map) = value {
        return map
            .iter()
            .filter_map(|(key, entry)| {
                let id = key.trim().parse::<u64>().ok()?;
                let mut adjustment = AccessoryAdjustment::from_value(entry);
                if adjustment.asset_id == 0 {
                    adjustment.asset_id = id;
                }
                Some(adjustment)
            })
            .collect();
    }
    Vec::new()
}

// ---------------------------------------------------------------------------
// Toy Store (`toys/v1/store`, `toys/v1/buy`, `toys/v1/recent`)
// ---------------------------------------------------------------------------

fn percent_at(value: &Value, key: &str) -> f64 {
    match value.get(key) {
        Some(Value::Number(number)) => number.as_f64().unwrap_or(0.0),
        Some(Value::String(text)) => text.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn id_list(value: &Value, key: &str) -> Vec<u64> {
    arr_at(value, key)
        .iter()
        .filter_map(|entry| {
            entry
                .as_u64()
                .or_else(|| opt_num_at(entry, "id"))
                .or_else(|| opt_num_at(entry, "assetId"))
        })
        .filter(|id| *id != 0)
        .collect()
}

/// One rarity tier of a Toy Store box.
#[derive(Debug, Clone, Default)]
pub struct ToyTier {
    pub name: String,
    pub ids: Vec<u64>,
    /// Chance of this rarity, in percent.
    pub chance: f64,
    /// Refund for a repeat of this rarity, in percent of the box price.
    pub refund: f64,
}

impl ToyTier {
    pub fn from_value(value: &Value) -> Self {
        Self {
            name: str_at(value, "name"),
            ids: id_list(value, "ids"),
            chance: percent_at(value, "chance"),
            refund: percent_at(value, "refund"),
        }
    }
}

/// One box on sale in the Toy Store.
#[derive(Debug, Clone, Default)]
pub struct ToyBox {
    pub slug: String,
    pub name: String,
    /// The shelf the box sits on (the site filters with `?shelf=`).
    pub shelf: String,
    pub description: String,
    /// Price of one box in Robux.
    pub price: u64,
    /// Rarity tiers with their items, odds and repeat refund.
    pub tiers: Vec<ToyTier>,
}

impl ToyBox {
    pub fn from_value(value: &Value) -> Self {
        Self {
            slug: str_at(value, "slug"),
            name: str_at(value, "name"),
            shelf: str_at(value, "shelf"),
            description: str_at(value, "description"),
            price: num_at(value, "price"),
            tiers: arr_at(value, "tiers")
                .iter()
                .map(ToyTier::from_value)
                .collect(),
        }
    }

    /// Every item this box can give, without repeats.
    pub fn item_ids(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = self
            .tiers
            .iter()
            .flat_map(|tier| tier.ids.iter().copied())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// No item in any tier: the site shows "Out of stock".
    pub fn out_of_stock(&self) -> bool {
        self.tiers.iter().all(|tier| tier.ids.is_empty())
    }

    /// How many of the box's items you own, out of the total.
    pub fn collected(&self, owned: &HashSet<u64>) -> (usize, usize) {
        let ids = self.item_ids();
        let have = ids.iter().filter(|id| owned.contains(id)).count();
        (have, ids.len())
    }
}

/// The whole Toy Store as `GET toys/v1/store` returns it: what is on sale, what
/// you own, the pack sizes on offer and the revision a purchase must name.
#[derive(Debug, Clone, Default)]
pub struct ToyStore {
    pub enabled: bool,
    /// Slug of the featured box, when there is one.
    pub featured: String,
    /// 0 hides the Recent pulls section.
    pub recent_limit: u64,
    pub revision: u64,
    /// Asset ids you already own among the boxes' items.
    pub owned: Vec<u64>,
    /// Pack sizes offered on each box page (the site's "Buy" / "Buy N" buttons).
    pub batches: Vec<u32>,
    /// Asset id -> item name, for the collector's checklist.
    pub assets: HashMap<u64, String>,
    pub boxes: Vec<ToyBox>,
    /// Asset id -> thumbnail (filled by the endpoint, not the server).
    pub icons: HashMap<u64, String>,
}

impl ToyStore {
    pub fn from_value(value: &Value) -> Self {
        Self {
            enabled: bool_at(value, "enabled"),
            featured: str_at(value, "featured"),
            recent_limit: num_at(value, "recentLimit"),
            revision: num_at(value, "revision"),
            owned: id_list(value, "owned"),
            batches: arr_at(value, "batches")
                .iter()
                .filter_map(Value::as_u64)
                .filter(|count| *count > 0)
                .map(|count| count as u32)
                .collect(),
            assets: toy_assets(value),
            boxes: first_array(value, &["boxes"])
                .iter()
                .map(ToyBox::from_value)
                .filter(|shop_box| !shop_box.slug.is_empty() || !shop_box.name.is_empty())
                .collect(),
            icons: HashMap::new(),
        }
    }

    pub fn owned_set(&self) -> HashSet<u64> {
        self.owned.iter().copied().collect()
    }

    pub fn box_by_slug(&self, slug: &str) -> Option<&ToyBox> {
        self.boxes.iter().find(|shop_box| shop_box.slug == slug)
    }
}

fn toy_assets(value: &Value) -> HashMap<u64, String> {
    let mut assets = HashMap::new();
    let Some(Value::Object(map)) = value.get("assets") else {
        return assets;
    };
    for (key, entry) in map {
        let Ok(id) = key.parse::<u64>() else { continue };
        let name = match entry {
            Value::String(text) => text.clone(),
            Value::Object(_) => optional_text(entry, &["name", "Name"]).unwrap_or_default(),
            _ => String::new(),
        };
        if id != 0 && !name.is_empty() {
            assets.insert(id, name);
        }
    }
    assets
}

/// The store body: `{ data: {...} }`, or the inner object itself.
pub fn toy_store(value: &Value) -> ToyStore {
    ToyStore::from_value(value.get("data").unwrap_or(value))
}

/// One item drawn from a Toy Store box.
#[derive(Debug, Clone, Default)]
pub struct ToyPull {
    pub id: u64,
    pub name: String,
    pub rarity: String,
    /// True when you already owned it; the listed refund applies.
    pub duplicate: bool,
    /// Refund in Robux for a duplicate.
    pub refund: u64,
}

impl ToyPull {
    pub fn from_value(value: &Value) -> Self {
        Self {
            id: opt_num_at(value, "id")
                .or_else(|| opt_num_at(value, "assetId"))
                .unwrap_or(0),
            name: str_at(value, "name"),
            rarity: str_at(value, "rarity"),
            duplicate: bool_at(value, "duplicate"),
            refund: num_at(value, "refund"),
        }
    }
}

/// What one purchase gave you: the items, and your balance afterwards.
#[derive(Debug, Clone, Default)]
pub struct ToyReceipt {
    pub pulls: Vec<ToyPull>,
    pub balance: u64,
    /// The owned list after the buy, when the server sends one.
    pub owned: Option<Vec<u64>>,
    /// Asset id -> thumbnail (filled by the endpoint, not the server).
    pub icons: HashMap<u64, String>,
}

impl ToyReceipt {
    pub fn from_value(value: &Value) -> Self {
        let owned = value.get("owned").and_then(Value::as_array).map(|list| {
            list.iter()
                .filter_map(|entry| {
                    entry
                        .as_u64()
                        .or_else(|| opt_num_at(entry, "id"))
                        .or_else(|| opt_num_at(entry, "assetId"))
                })
                .filter(|id| *id != 0)
                .collect()
        });
        Self {
            pulls: first_array(value, &["pulls"])
                .iter()
                .map(ToyPull::from_value)
                .filter(|pull| pull.id != 0 || !pull.name.is_empty())
                .collect(),
            balance: num_at(value, "balance"),
            owned,
            icons: HashMap::new(),
        }
    }
}

/// The receipt body: `{ data: {...} }`, or the inner object itself.
pub fn toy_receipt(value: &Value) -> ToyReceipt {
    ToyReceipt::from_value(value.get("data").unwrap_or(value))
}

/// One row of the store's Recent pulls list.
#[derive(Debug, Clone, Default)]
pub struct ToyRecentPull {
    pub asset_id: u64,
    pub name: String,
    pub username: String,
    /// Slug of the box it came from.
    pub slug: String,
    pub rarity: String,
}

impl ToyRecentPull {
    pub fn from_value(value: &Value) -> Self {
        let asset_id = opt_num_at(value, "assetId")
            .or_else(|| opt_num_at(value, "id"))
            .unwrap_or(0);
        Self {
            asset_id,
            name: str_at(value, "name"),
            username: str_at(value, "username"),
            slug: str_at(value, "slug"),
            rarity: str_at(value, "rarity"),
        }
    }
}

/// Recent pulls plus their thumbnails.
#[derive(Debug, Clone, Default)]
pub struct ToyRecentPage {
    pub items: Vec<ToyRecentPull>,
    /// Asset id -> thumbnail.
    pub icons: HashMap<u64, String>,
}

/// The recent body is a bare list in `data`, or an object holding `items`.
pub fn toy_recent(value: &Value) -> ToyRecentPage {
    let data = value.get("data").unwrap_or(value);
    ToyRecentPage {
        items: first_array(data, &["items"])
            .iter()
            .map(ToyRecentPull::from_value)
            .filter(|pull| pull.asset_id != 0)
            .collect(),
        icons: HashMap::new(),
    }
}

/// The signed-in user's referral code and signup stats, as
/// `GET develop/v1/referrals/me` returns it. `code` is empty when the account
/// has not claimed a code yet.
#[derive(Debug, Clone, Default)]
pub struct ReferralInfo {
    pub code: String,
    /// False when the site switched the code off; new signups cannot use it.
    pub is_active: bool,
    /// How many players signed up with the code.
    pub signups: u64,
    /// Robux earned from the code so far.
    pub earned_robux: u64,
    /// Robux you get for each new signup.
    pub reward_robux: u64,
    /// Robux the new user gets for signing up with the code.
    pub signup_bonus_robux: u64,
    pub recent: Vec<ReferralSignup>,
}

impl ReferralInfo {
    pub fn from_value(value: &Value) -> Self {
        Self {
            code: str_at(value, "code"),
            is_active: value
                .get("isActive")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            signups: num_at(value, "signups"),
            earned_robux: num_at(value, "earnedRobux"),
            reward_robux: num_at(value, "rewardRobux"),
            signup_bonus_robux: num_at(value, "signupBonusRobux"),
            recent: first_array(value, &["recent"])
                .iter()
                .map(ReferralSignup::from_value)
                .filter(|signup| signup.user_id != 0 || !signup.username.is_empty())
                .collect(),
        }
    }
}

/// One player who signed up with your referral code.
#[derive(Debug, Clone, Default)]
pub struct ReferralSignup {
    pub user_id: u64,
    pub username: String,
    /// As the site sends it, e.g. `2026-12-20T19:00:00.000Z`.
    pub joined_at: String,
    /// Robux you earned from this signup.
    pub reward_robux: u64,
}

impl ReferralSignup {
    pub fn from_value(value: &Value) -> Self {
        Self {
            user_id: num_at(value, "userId"),
            username: str_at(value, "username"),
            joined_at: str_at(value, "joinedAt"),
            reward_robux: num_at(value, "rewardRobux"),
        }
    }
}

/// The me body: `{ data: {...} }`, or the inner object itself.
pub fn referral_info(value: &Value) -> ReferralInfo {
    ReferralInfo::from_value(value.get("data").unwrap_or(value))
}

/// The code a create call saved: `data.code`, `data` as text, or `code` at the top.
pub fn referral_created_code(value: &Value) -> String {
    let data = value.get("data").unwrap_or(value);
    match data {
        Value::String(text) => text.trim().to_string(),
        _ => {
            let code = str_at(data, "code");
            if code.is_empty() {
                str_at(value, "code")
            } else {
                code
            }
        }
    }
}

/// One entry of `avatar/v1/avatar-rules` `bodyColorsPalette`.
#[derive(Debug, Clone, Default)]
pub struct PaletteColour {
    /// `#RRGGBB`.
    pub hex: String,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct GroupsBundle {
    pub groups: Vec<UserGroup>,
    pub icons: HashMap<u64, String>,
}

#[derive(Debug, Clone, Default)]
pub struct GroupDetail {
    pub info: GroupInfo,
    pub roles: Vec<(String, u64)>,
    pub wall: Vec<WallPost>,
    pub icon: Option<String>,
    /// Headshots of wall posters, by user id.
    pub wall_icons: HashMap<u64, String>,
}

#[derive(Debug, Clone, Default)]
pub struct InventoryBundle {
    pub owned: Vec<u64>,
    pub collectibles: Vec<Collectible>,
    pub icons: HashMap<u64, String>,
}

#[derive(Debug, Clone, Default)]
pub struct ProfileBundle {
    pub user: UserProfile,
    pub status: String,
    pub followers: u64,
    pub following: u64,
    pub friends: Vec<Friend>,
    pub icons: HashMap<u64, String>,
    pub badges: Vec<Badge>,
    pub groups: Vec<UserGroup>,
    pub group_icons: HashMap<u64, String>,
    pub games: Vec<Game>,
    pub game_icons: HashMap<u64, String>,
    pub avatar: Option<String>,
}

/// One row of `economy/v2/users/{id}/transactions`.
#[derive(Debug, Clone, Default)]
pub struct Transaction {
    pub id: u64,
    pub kind: String,
    pub created: String,
    pub pending: bool,
    pub agent_id: u64,
    pub agent_name: String,
    /// `User` or `Group`.
    pub agent_type: String,
    pub item_id: u64,
    pub item_name: String,
    pub item_kind: String,
    pub amount: i64,
    pub currency: String,
}

impl Transaction {
    pub fn from_value(value: &Value) -> Self {
        let empty = Value::Null;
        let agent = value.get("agent").unwrap_or(&empty);
        let details = value.get("details").unwrap_or(&empty);
        let currency = value.get("currency").unwrap_or(&empty);
        let amount = match currency.get("amount") {
            Some(Value::Number(number)) => number
                .as_i64()
                .or_else(|| number.as_f64().map(|float| float as i64))
                .unwrap_or(0),
            Some(Value::String(text)) => text.parse().unwrap_or(0),
            _ => 0,
        };
        Self {
            id: num_at(value, "id"),
            kind: str_at(value, "transactionType"),
            created: str_at(value, "created"),
            pending: bool_at(value, "isPending"),
            agent_id: num_at(agent, "id"),
            agent_name: str_at(agent, "name"),
            agent_type: str_at(agent, "type"),
            item_id: num_at(details, "id"),
            item_name: str_at(details, "name"),
            item_kind: str_at(details, "type"),
            amount,
            currency: str_at(currency, "type"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TransactionsPage {
    pub items: Vec<Transaction>,
    /// Headshots of the users in the list, by user id.
    pub icons: HashMap<u64, String>,
    pub next: Option<String>,
}

/// One private message or announcement from `privatemessages/v1`.
#[derive(Debug, Clone, Default)]
pub struct Message {
    pub id: u64,
    pub sender_id: u64,
    pub sender_name: String,
    pub recipient_id: u64,
    pub recipient_name: String,
    pub subject: String,
    pub body: String,
    pub created: String,
    pub is_read: bool,
    pub is_system: bool,
}

impl Message {
    pub fn from_value(value: &Value) -> Self {
        let empty = Value::Null;
        let sender = value.get("sender").unwrap_or(&empty);
        let recipient = value.get("recipient").unwrap_or(&empty);
        Self {
            id: num_at(value, "id"),
            sender_id: num_at(sender, "id"),
            sender_name: optional_text(sender, &["name", "displayName"]).unwrap_or_default(),
            recipient_id: num_at(recipient, "id"),
            recipient_name: optional_text(recipient, &["name", "displayName"])
                .unwrap_or_default(),
            subject: str_at(value, "subject"),
            body: str_at(value, "body"),
            created: str_at(value, "created"),
            // Announcements carry no read flag; they are not "unread".
            is_read: value.get("isRead").and_then(Value::as_bool).unwrap_or(true),
            is_system: bool_at(value, "isSystemMessage"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MessagesPage {
    pub items: Vec<Message>,
    /// Headshots of the people in the list, by user id.
    pub icons: HashMap<u64, String>,
    /// `totalCollectionSize`. The response's `totalPages` is not trustworthy (it
    /// said 1 for 35 messages at 20 a page), so paging goes by this count.
    pub total: u64,
}

/// One row of `trades/v1/trades/{tab}`. `user` is always the other party.
#[derive(Debug, Clone, Default)]
pub struct TradeSummary {
    pub id: u64,
    pub partner_id: u64,
    pub partner_name: String,
    pub created: String,
    pub expiration: String,
    pub is_active: bool,
    pub status: String,
}

impl TradeSummary {
    pub fn from_value(value: &Value) -> Self {
        let empty = Value::Null;
        let user = value.get("user").unwrap_or(&empty);
        Self {
            id: num_at(value, "id"),
            partner_id: num_at(user, "id"),
            partner_name: optional_text(user, &["name", "displayName"]).unwrap_or_default(),
            created: str_at(value, "created"),
            expiration: str_at(value, "expiration"),
            is_active: bool_at(value, "isActive"),
            status: str_at(value, "status"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TradesPage {
    pub items: Vec<TradeSummary>,
    /// Partner headshots by user id.
    pub icons: HashMap<u64, String>,
    pub next: Option<String>,
}

/// One copy of an item on one side of a trade.
#[derive(Debug, Clone, Default)]
pub struct TradeAsset {
    pub user_asset_id: u64,
    pub asset_id: u64,
    pub name: String,
    pub serial: Option<u64>,
    pub rap: u64,
}

impl TradeAsset {
    pub fn from_value(value: &Value) -> Self {
        Self {
            user_asset_id: num_at(value, "id"),
            asset_id: num_at(value, "assetId"),
            name: str_at(value, "name"),
            serial: opt_num_at(value, "serialNumber"),
            rap: num_at(value, "recentAveragePrice"),
        }
    }
}

/// One side of a trade. `robux` was null on every trade checked.
#[derive(Debug, Clone, Default)]
pub struct TradeOffer {
    pub user_id: u64,
    pub user_name: String,
    pub assets: Vec<TradeAsset>,
    pub robux: Option<u64>,
}

impl TradeOffer {
    pub fn from_value(value: &Value) -> Self {
        let empty = Value::Null;
        let user = value.get("user").unwrap_or(&empty);
        Self {
            user_id: num_at(user, "id"),
            user_name: optional_text(user, &["name", "displayName"]).unwrap_or_default(),
            assets: arr_at(value, "userAssets")
                .iter()
                .map(TradeAsset::from_value)
                .collect(),
            robux: opt_num_at(value, "robux").filter(|robux| *robux > 0),
        }
    }

    pub fn total_rap(&self) -> u64 {
        self.assets.iter().map(|asset| asset.rap).sum()
    }
}

/// `trades/v1/trades/{id}`. The order of `offers` is not fixed (your side came
/// first on outbound and completed trades but second on an inactive one), so
/// sides are told apart by user id, never by position.
#[derive(Debug, Clone, Default)]
pub struct TradeDetail {
    pub id: u64,
    pub status: String,
    pub created: String,
    pub expiration: String,
    pub is_active: bool,
    pub offers: Vec<TradeOffer>,
    /// Item thumbnails by asset id.
    pub icons: HashMap<u64, String>,
}

impl TradeDetail {
    pub fn from_value(value: &Value) -> Self {
        Self {
            id: num_at(value, "id"),
            status: str_at(value, "status"),
            created: str_at(value, "created"),
            expiration: str_at(value, "expiration"),
            is_active: bool_at(value, "isActive"),
            offers: arr_at(value, "offers")
                .iter()
                .map(TradeOffer::from_value)
                .collect(),
            icons: HashMap::new(),
        }
    }
}

/// One pending request from `friends/v1/my/friends/requests`. The item is the
/// sender's user record (`id`, `name`, `displayName`, `created`), which is how the
/// site's own notification code reads it.
#[derive(Debug, Clone, Default)]
pub struct FriendRequest {
    pub user_id: u64,
    pub name: String,
    pub display_name: String,
    pub created: String,
}

impl FriendRequest {
    pub fn from_value(value: &Value) -> Self {
        let name = optional_text(value, &["name", "username"]).unwrap_or_default();
        let display_name = optional_text(value, &["displayName"]).unwrap_or_else(|| name.clone());
        Self {
            user_id: num_at(value, "id"),
            name,
            display_name,
            created: str_at(value, "created"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FriendRequestsBundle {
    pub items: Vec<FriendRequest>,
    pub icons: HashMap<u64, String>,
}

/// What the Sell window needs about one copy of a collectible.
#[derive(Debug, Clone, Default)]
pub struct ResaleInfo {
    /// Your asking price for this copy; `None` when it is not on sale.
    pub my_price: Option<u64>,
    /// The site lists this copy as one that can be put on sale at all.
    pub resellable: bool,
    /// Copies the creator still has to sell at its own price. While this is
    /// above zero the item is still for sale and cannot be resold.
    pub number_remaining: u64,
    /// Cheapest copy someone else is selling, if any.
    pub lowest_other: Option<u64>,
    /// How many other copies are on sale.
    pub other_sellers: usize,
    pub sales: u64,
    pub rap: u64,
    /// Per-day price and sales history, for the chart.
    pub history: Option<ResaleData>,
}

/// `HairAccessory` -> `Hair Accessory`.
pub fn spaced_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 4);
    for (index, character) in text.chars().enumerate() {
        if index > 0 && character.is_ascii_uppercase() {
            out.push(' ');
        }
        out.push(character);
    }
    out
}

/// Votes on one game plus whether, and how, you voted.
#[derive(Debug, Clone, Default)]
pub struct GameVoteState {
    pub up: u64,
    pub down: u64,
    /// `Some(true)` thumbs up, `Some(false)` thumbs down, `None` no vote.
    pub user_vote: Option<bool>,
    pub can_vote: bool,
    /// Why voting is not allowed, when the site says.
    pub reason: Option<String>,
}

/// Someone's tradeable collectibles with their thumbnails, for the trade builder.
#[derive(Debug, Clone, Default)]
pub struct TradeInventory {
    /// Highest RAP first.
    pub items: Vec<Collectible>,
    /// Asset id -> thumbnail.
    pub icons: HashMap<u64, String>,
}

// ---------------------------------------------------------------------------
// Chat (`chat/v2`, shapes from the site's `app-shell-chat-signalr.js`)
// ---------------------------------------------------------------------------

/// Message ids may be numbers or strings; keep them as text.
pub fn id_text(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatMessage {
    pub id: String,
    pub content: String,
    /// ISO time as the site sends it.
    pub sent: String,
    pub sender_id: u64,
    pub read: bool,
}

impl ChatMessage {
    pub fn from_value(value: &Value) -> Self {
        Self {
            id: id_text(value, "id"),
            content: value
                .get("content")
                .or_else(|| value.get("message"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            sent: str_at(value, "sent"),
            sender_id: opt_num_at(value, "senderTargetId")
                .or_else(|| opt_num_at(value, "senderUserId"))
                .or_else(|| opt_num_at(value, "userId"))
                .unwrap_or(0),
            read: bool_at(value, "read"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ChatParticipant {
    pub id: u64,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatConversation {
    pub id: u64,
    pub title: String,
    /// `OneToOneConversation`, `MultiUserConversation`, …
    pub kind: String,
    pub participants: Vec<ChatParticipant>,
    pub unread: bool,
    pub latest: Option<ChatMessage>,
}

impl ChatConversation {
    pub fn from_value(value: &Value) -> Self {
        let participants = arr_at(value, "participants")
            .iter()
            .map(|participant| ChatParticipant {
                id: opt_num_at(participant, "targetId")
                    .or_else(|| opt_num_at(participant, "userId"))
                    .unwrap_or(0),
                name: participant
                    .get("name")
                    .or_else(|| participant.get("displayName"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
            .collect();
        let latest = value
            .get("latest")
            .or_else(|| value.get("lastMessage"))
            .filter(|latest| latest.is_object())
            .map(ChatMessage::from_value);
        Self {
            id: num_at(value, "id"),
            // `title` is null on this site; the name shown is `titleForViewer`.
            title: value
                .get("conversationTitle")
                .and_then(|title| title.get("titleForViewer"))
                .and_then(Value::as_str)
                .filter(|title| !title.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| str_at(value, "title")),
            kind: str_at(value, "conversationType"),
            participants,
            unread: bool_at(value, "hasUnreadMessages"),
            latest,
        }
    }

    /// The first participant who is not you.
    pub fn other(&self, me: u64) -> Option<&ChatParticipant> {
        self.participants
            .iter()
            .find(|participant| participant.id != me && participant.id != 0)
    }

    /// What to call the conversation in the list.
    pub fn label(&self, me: u64) -> String {
        if !self.title.trim().is_empty() {
            return self.title.clone();
        }
        let names: Vec<&str> = self
            .participants
            .iter()
            .filter(|participant| participant.id != me && !participant.name.is_empty())
            .map(|participant| participant.name.as_str())
            .collect();
        if names.is_empty() {
            format!("Conversation {}", self.id)
        } else {
            names.join(", ")
        }
    }
}

/// The Chat screen's list: conversations, friends you could start one with, and
/// headshots for everyone in either.
#[derive(Debug, Clone, Default)]
pub struct ChatBundle {
    pub conversations: Vec<ChatConversation>,
    /// Friends who have no one-to-one conversation with you yet.
    pub friends: Vec<Friend>,
    pub icons: HashMap<u64, String>,
    /// From `chat-settings`; `false` means the site has chat switched off for you.
    pub chat_enabled: bool,
}

#[cfg(test)]
mod chat_tests {
    use super::*;

    /// The shape `get-user-conversations` and `get-messages` really return
    /// (values made up).
    #[test]
    fn parses_the_live_chat_shapes() {
        let conversation: Value = serde_json::from_str(
            r#"{"id":12,"title":null,"conversationTitle":{"titleForViewer":"Friend","isDefaultTitle":true},
                "conversationType":"OneToOneConversation","conversationUniverse":null,"hasUnreadMessages":true,
                "participants":[{"type":"User","targetId":1,"name":"Me"},{"type":"User","targetId":2,"name":"Friend"}]}"#,
        )
        .unwrap();
        let conversation = ChatConversation::from_value(&conversation);
        assert_eq!(conversation.id, 12);
        assert_eq!(conversation.label(1), "Friend");
        assert_eq!(conversation.other(1).map(|other| other.id), Some(2));
        assert!(conversation.unread);

        let message: Value = serde_json::from_str(
            r#"{"id":"c0ffee-1234","sent":"2026-11-16T19:00:00Z","read":false,"senderTargetId":2,"content":"hey","messageType":"PlainText"}"#,
        )
        .unwrap();
        let message = ChatMessage::from_value(&message);
        assert_eq!((message.id.as_str(), message.sender_id, message.content.as_str()), ("c0ffee-1234", 2, "hey"));
    }
}

// ---------------------------------------------------------------------------
// Game servers (`/games/getgameinstancesjson`, the old Roblox shape)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct ServerPlayer {
    pub id: u64,
    pub name: String,
    pub headshot: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct GameServer {
    pub job_id: String,
    pub capacity: u64,
    pub players: Vec<ServerPlayer>,
    pub ping: u64,
    pub fps: u64,
    pub can_join: bool,
}

impl GameServer {
    pub fn from_value(value: &Value) -> Self {
        let job_id = optional_text(value, &["jobId", "JobId", "Guid"]).unwrap_or_default();
        let players = arr_at(value, "CurrentPlayers")
            .iter()
            .map(|player| ServerPlayer {
                id: num_at(player, "Id"),
                name: str_at(player, "Username"),
                headshot: player
                    .get("Thumbnail")
                    .and_then(|thumbnail| thumbnail.get("Url"))
                    .and_then(Value::as_str)
                    .filter(|url| !url.is_empty())
                    .map(str::to_string),
            })
            .collect();
        Self {
            job_id,
            capacity: num_at(value, "Capacity"),
            players,
            ping: num_at(value, "Ping"),
            fps: num_at(value, "Fps"),
            // Missing means the site did not say no.
            can_join: value.get("UserCanJoin").and_then(Value::as_bool).unwrap_or(true),
        }
    }

    pub fn is_full(&self) -> bool {
        self.capacity > 0 && self.players.len() as u64 >= self.capacity
    }
}

#[derive(Debug, Clone, Default)]
pub struct ServerPage {
    pub place_id: u64,
    pub servers: Vec<GameServer>,
    pub total: u64,
}

#[cfg(test)]
mod server_tests {
    use super::*;

    /// The live shape of one `Collection` entry (values made up).
    #[test]
    fn parses_a_server() {
        let value: Value = serde_json::from_str(
            r#"{"Guid":"g-1","jobId":"job-1","PlaceId":5,"Capacity":6,"Ping":77,"Fps":60,
                "UserCanJoin":true,"PlayersCapacity":"2 of 6","JoinScript":null,
                "CurrentPlayers":[{"Id":36,"Username":"A","Thumbnail":{"IsFinal":true,"Url":"https://x/a.png"}},
                                  {"Id":245,"Username":"B","Thumbnail":{"IsFinal":true,"Url":""}}]}"#,
        )
        .unwrap();
        let server = GameServer::from_value(&value);
        assert_eq!(server.job_id, "job-1");
        assert_eq!((server.capacity, server.ping, server.fps), (6, 77, 60));
        assert_eq!(server.players.len(), 2);
        assert_eq!(server.players[0].headshot.as_deref(), Some("https://x/a.png"));
        assert!(server.players[1].headshot.is_none());
        assert!(server.can_join && !server.is_full());
    }
}

#[cfg(test)]
mod catalog_tests {
    use super::*;

    fn item(json: &str) -> CatalogItem {
        CatalogItem::from_value(&serde_json::from_str(json).unwrap())
    }

    /// The live shape of a limited the creator no longer sells (values made up).
    #[test]
    fn limiteds_are_resold_not_off_sale() {
        let unique = item(r#"{"id":1,"itemRestrictions":["LimitedUnique"],"isForSale":false,"price":100,"lowestPrice":550,"priceStatus":null}"#);
        assert!(!unique.off_sale && unique.resold);
        assert_eq!((unique.price, unique.resale_price, unique.limited_tag()), (None, Some(550), Some("LIMITED U")));

        let limited = item(r#"{"id":2,"itemRestrictions":["Limited"],"isForSale":false,"price":65}"#);
        assert!(!limited.off_sale && limited.resold && limited.resale_price.is_none());
        assert_eq!(limited.limited_tag(), Some("LIMITED"));

        // Still sold by the creator: the normal price.
        let fresh = item(r#"{"id":3,"itemRestrictions":["LimitedUnique"],"isForSale":true,"price":200}"#);
        assert!(!fresh.resold && !fresh.off_sale);
        assert_eq!(fresh.price, Some(200));

        // Ordinary items are unchanged.
        let gone = item(r#"{"id":4,"itemRestrictions":[],"isForSale":false,"price":10}"#);
        assert!(gone.off_sale && !gone.resold && gone.limited_tag().is_none());
    }
}

// ---------------------------------------------------------------------------
// Resellers of a limited (`economy/v1/assets/{id}/resellers`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reseller {
    pub user_asset_id: u64,
    pub seller_id: u64,
    pub seller_name: String,
    pub price: u64,
    /// Only numbered (LimitedUnique) copies have one.
    pub serial: Option<u64>,
}

impl Reseller {
    pub fn from_value(value: &Value) -> Self {
        let empty = Value::Null;
        let seller = value.get("seller").unwrap_or(&empty);
        Self {
            user_asset_id: num_at(value, "userAssetId"),
            seller_id: num_at(seller, "id"),
            seller_name: str_at(seller, "name"),
            price: num_at(value, "price"),
            serial: opt_num_at(value, "serialNumber").filter(|serial| *serial > 0),
        }
    }
}

/// Cheapest first; equal prices by lowest serial.
pub fn sort_resellers(items: &mut [Reseller]) {
    items.sort_by(|a, b| {
        a.price
            .cmp(&b.price)
            .then(a.serial.unwrap_or(u64::MAX).cmp(&b.serial.unwrap_or(u64::MAX)))
    });
}

#[derive(Debug, Clone, Default)]
pub struct ResellersPage {
    pub asset_id: u64,
    pub items: Vec<Reseller>,
    /// Seller headshots by user id.
    pub icons: HashMap<u64, String>,
    pub next: Option<String>,
}

#[cfg(test)]
mod reseller_tests {
    use super::*;

    #[test]
    fn parses_and_sorts_cheapest_first() {
        let value: Value = serde_json::from_str(
            r#"{"nextPageCursor":null,"data":[
                {"userAssetId":1,"seller":{"id":7,"type":"User","name":"B"},"price":900,"serialNumber":3},
                {"userAssetId":2,"seller":{"id":8,"type":"User","name":"A"},"price":550,"serialNumber":12},
                {"userAssetId":3,"seller":{"id":9,"type":"User","name":"C"},"price":550,"serialNumber":4},
                {"userAssetId":4,"seller":{"id":6,"type":"User","name":"D"},"price":600,"serialNumber":null}]}"#,
        )
        .unwrap();
        let mut items: Vec<Reseller> = first_array(&value, &["data"]).iter().map(Reseller::from_value).collect();
        sort_resellers(&mut items);
        let order: Vec<u64> = items.iter().map(|item| item.user_asset_id).collect();
        assert_eq!(order, vec![3, 2, 4, 1]);
        assert_eq!(items[0].serial, Some(4));
        assert_eq!(items[2].serial, None);
        assert_eq!(items[1].seller_name, "A");
    }
}

// ---------------------------------------------------------------------------
// Resale history of a limited (`economy/v1/assets/{id}/resale-data`)
// ---------------------------------------------------------------------------

/// Days since 1970-01-01 for an ISO date (`2026-07-27T05:00:00Z`).
pub fn day_number(date: &str) -> Option<i64> {
    let mut parts = date.get(..10)?.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let month_index = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * month_index + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// One day with sales: its average sale price and how many sold.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ResalePoint {
    pub day: i64,
    pub price: u64,
    pub volume: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ResaleData {
    pub asset_id: u64,
    pub rap: u64,
    pub sales: u64,
    pub stock: u64,
    pub total_copies: u64,
    pub remaining: u64,
    /// Oldest first.
    pub points: Vec<ResalePoint>,
}

impl ResaleData {
    pub fn from_value(asset_id: u64, value: &Value) -> Self {
        let mut points: Vec<ResalePoint> = Vec::new();
        for (key, is_price) in [("priceDataPoints", true), ("volumeDataPoints", false)] {
            for entry in arr_at(value, key) {
                let Some(day) = day_number(&str_at(entry, "date")) else { continue };
                let amount = num_at(entry, "value");
                let point = match points.iter_mut().find(|point| point.day == day) {
                    Some(point) => point,
                    None => {
                        points.push(ResalePoint { day, ..Default::default() });
                        points.last_mut().expect("just pushed")
                    }
                };
                if is_price {
                    point.price = amount;
                } else {
                    point.volume = amount;
                }
            }
        }
        points.sort_by_key(|point| point.day);
        Self {
            asset_id,
            rap: num_at(value, "recentAveragePrice"),
            sales: num_at(value, "sales"),
            stock: num_at(value, "assetStock"),
            total_copies: num_at(value, "totalCopies"),
            remaining: num_at(value, "numberRemaining"),
            points,
        }
    }
}

#[cfg(test)]
mod resale_tests {
    use super::*;

    #[test]
    fn day_numbers() {
        assert_eq!(day_number("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(day_number("2000-03-01"), Some(11_017));
        assert_eq!(day_number("2026-11-16T05:00:00Z"), Some(20_773));
        assert_eq!(day_number("junk"), None);
    }

    /// The live shape (values made up), with the two series merged by day.
    #[test]
    fn merges_price_and_volume_by_day() {
        let value: Value = serde_json::from_str(
            r#"{"assetStock":300,"sales":300,"numberRemaining":0,"recentAveragePrice":439,"totalCopies":300,
                "priceDataPoints":[{"value":500,"date":"2026-07-28T05:00:00Z"},{"value":400,"date":"2026-07-27T05:00:00Z"}],
                "volumeDataPoints":[{"value":2,"date":"2026-07-27T05:00:00Z"},{"value":5,"date":"2026-07-28T05:00:00Z"}]}"#,
        )
        .unwrap();
        let data = ResaleData::from_value(9, &value);
        assert_eq!((data.rap, data.sales, data.total_copies), (439, 300, 300));
        assert_eq!(data.points.len(), 2);
        assert_eq!((data.points[0].price, data.points[0].volume), (400, 2));
        assert_eq!((data.points[1].price, data.points[1].volume), (500, 5));
        assert!(data.points[0].day < data.points[1].day);
    }
}

#[cfg(test)]
mod wear_tests {
    use super::*;

    fn asset(id: u64, type_id: u64) -> WornAsset {
        WornAsset {
            id,
            name: format!("item {id}"),
            asset_type: asset_type_name(type_id).unwrap_or_default().to_string(),
            type_id,
        }
    }

    #[test]
    fn one_per_slot_replaces_the_old_one() {
        let worn = vec![asset(1, 11), asset(2, 8)];
        let (next, off) = wear_item(&worn, &asset(3, 11)).unwrap();
        assert_eq!(next.iter().map(|a| a.id).collect::<Vec<_>>(), vec![2, 3]);
        assert_eq!(off, vec!["item 1".to_string()]);
        // Already worn: nothing changes.
        let (same, off) = wear_item(&worn, &asset(2, 8)).unwrap();
        assert_eq!(same.len(), 2);
        assert!(off.is_empty());
    }

    #[test]
    fn accessories_evict_at_eight_and_hair_at_three() {
        // Seven hats plus one hair: hair does not count toward the eight.
        let mut worn: Vec<WornAsset> = (1..=7).map(|id| asset(id, 8)).collect();
        worn.push(asset(20, 41));
        let (next, off) = wear_item(&worn, &asset(8, 8)).unwrap();
        assert_eq!((next.len(), off.len()), (9, 0));
        // The ninth accessory pushes out the first one.
        let (next, off) = wear_item(&next, &asset(9, 42)).unwrap();
        assert_eq!((next.len(), off.len()), (9, 1));
        assert_eq!(off[0], "item 1");
        // Hair is capped at three.
        let hair: Vec<WornAsset> = (30..=32).map(|id| asset(id, 41)).collect();
        let (next, off) = wear_item(&hair, &asset(33, 41)).unwrap();
        assert_eq!(next.len(), 3);
        assert_eq!(off, vec!["item 30".to_string()]);
    }

    #[test]
    fn emotes_stop_at_eight() {
        let worn: Vec<WornAsset> = (1..=8).map(|id| asset(id, 61)).collect();
        assert!(wear_item(&worn, &asset(9, 61)).is_err());
        assert!(wear_item(&worn[..7], &asset(9, 61)).is_ok());
    }

    #[test]
    fn a_package_takes_the_body_parts_with_it() {
        let worn = vec![asset(1, 17), asset(2, 27), asset(3, 11)];
        let (next, off) = wear_item(&worn, &asset(4, 32)).unwrap();
        assert_eq!(next.iter().map(|a| a.id).collect::<Vec<_>>(), vec![3, 4]);
        assert_eq!(off, vec!["item 1".to_string(), "item 2".to_string()]);
    }

    #[test]
    fn reads_the_classic_inventory_list() {
        let value: Value = serde_json::from_str(
            r#"{"IsValid":true,"Data":{"nextPageCursor":"10","Items":[{"Item":{"AssetId":123109,"Name":"Hot Pink 8-Bit Headphones","AssetType":8}}]}}"#,
        )
        .unwrap();
        let page = wear_page(&value);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, 123109);
        assert_eq!(page.items[0].type_id, 8);
        assert_eq!(page.items[0].asset_type, "Hat");
        assert_eq!(page.next.as_deref(), Some("10"));
    }
}

#[cfg(test)]
mod toys_tests {
    use super::*;

    #[test]
    fn reads_the_store_shape() {
        let value: Value = serde_json::from_str(
            r##"{"data":{"enabled":true,"title":"Toy Store","featured":"starter","recentLimit":12,"revision":7,
                "owned":[101],"batches":[1,3],"assets":{"101":"Red Cap","102":"Blue Hat"},
                "boxes":[{"slug":"starter","name":"Starter Box","shelf":"Classic","description":"Three items","price":50,"color":"#f00","shade":"#900","plate":"#fff","label":"HEXIUM",
                    "tiers":[{"name":"Rare","ids":[102],"chance":25.5,"refund":50},{"name":"Common","ids":[101,102],"chance":74.5,"refund":20}]}]}}"##,
        )
        .unwrap();
        let store = toy_store(&value);
        assert!(store.enabled);
        assert_eq!((store.revision, store.recent_limit), (7, 12));
        assert_eq!(store.owned, vec![101]);
        assert_eq!(store.batches, vec![1, 3]);
        assert_eq!(store.assets.get(&101).map(String::as_str), Some("Red Cap"));
        assert_eq!(store.boxes.len(), 1);
        let shop_box = &store.boxes[0];
        assert_eq!(shop_box.slug, "starter");
        assert_eq!(shop_box.price, 50);
        assert_eq!(shop_box.tiers.len(), 2);
        assert_eq!(shop_box.tiers[0].chance, 25.5);
        assert_eq!(shop_box.tiers[0].refund, 50.0);
        assert!(!shop_box.out_of_stock());
        // Two different items, even though one is in both tiers.
        assert_eq!(shop_box.item_ids(), vec![101, 102]);
        let owned = store.owned_set();
        assert_eq!(shop_box.collected(&owned), (1, 2));
    }

    #[test]
    fn reads_the_receipt_and_recent_list() {
        let receipt: Value = serde_json::from_str(
            r#"{"data":{"pulls":[{"id":101,"name":"Red Cap","rarity":"Common","duplicate":true,"refund":10},{"id":103,"name":"Gold Crown","rarity":"Elite","duplicate":false,"refund":0}],"balance":440,"owned":[101,103]}}"#,
        )
        .unwrap();
        let receipt = toy_receipt(&receipt);
        assert_eq!(receipt.balance, 440);
        assert_eq!(receipt.pulls.len(), 2);
        assert!(receipt.pulls[0].duplicate);
        assert_eq!(receipt.pulls[0].refund, 10);
        assert_eq!(receipt.pulls[1].rarity, "Elite");
        assert_eq!(receipt.owned, Some(vec![101, 103]));

        let recent: Value = serde_json::from_str(
            r#"{"data":[{"id":9,"assetId":202,"name":"Blue Hat","username":"someone","slug":"starter","rarity":"Uncommon","createdAt":"2026-12-20T19:00:00Z"}]}"#,
        )
        .unwrap();
        let page = toy_recent(&recent);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].asset_id, 202);
        assert_eq!(page.items[0].username, "someone");
        assert_eq!(page.items[0].slug, "starter");
    }
}

#[cfg(test)]
mod referral_tests {
    use super::*;

    #[test]
    fn reads_the_referral_shape() {
        let value: Value = serde_json::from_str(
            r#"{"data":{"code":"HEX","isActive":true,"signups":2,"earnedRobux":50,"rewardRobux":25,"signupBonusRobux":100,
                "recent":[{"userId":7,"username":"bob","joinedAt":"2026-12-20T10:00:00.000Z","rewardRobux":25}]}}"#,
        )
        .unwrap();
        let info = referral_info(&value);
        assert_eq!(info.code, "HEX");
        assert!(info.is_active);
        assert_eq!((info.signups, info.earned_robux), (2, 50));
        assert_eq!((info.reward_robux, info.signup_bonus_robux), (25, 100));
        assert_eq!(info.recent.len(), 1);
        assert_eq!(info.recent[0].user_id, 7);
        assert_eq!(info.recent[0].username, "bob");
        assert_eq!(info.recent[0].reward_robux, 25);

        // No code yet: the page shows the create form.
        let fresh: Value = serde_json::from_str(r#"{"data":{"code":null}}"#).unwrap();
        assert!(referral_info(&fresh).code.is_empty());
        // isActive missing is treated as on rather than disabled.
        assert!(referral_info(&fresh).is_active);
    }

    #[test]
    fn reads_the_created_code() {
        let value: Value = serde_json::from_str(r#"{"data":{"code":"HEX"}}"#).unwrap();
        assert_eq!(referral_created_code(&value), "HEX");
        let bare: Value = serde_json::from_str(r#"{"data":"HEX"}"#).unwrap();
        assert_eq!(referral_created_code(&bare), "HEX");
    }
}
