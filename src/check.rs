//! `--check`: hit every read endpoint once and report what actually parsed.
//!
//! Reads the session cookie from `HEXIUM_COOKIE` (falling back to the cookie the
//! GUI stored), walks the documented read surface sequentially, and prints one
//! line per endpoint: verdict, path, latency and what came back. Exit codes:
//! `0` everything passed, `1` at least one failure, `2` no cookie available.
//!
//! The cookie itself is never printed, logged or summarised.

use std::time::Instant;

use serde_json::Value;

use crate::api::{endpoints, models, ApiClient, ApiError};
use crate::config::Config;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Pass,
    Warn,
    Fail,
}

struct Row {
    name: &'static str,
    detail: String,
    verdict: Verdict,
    ms: u128,
}

/// Gives the assertion closures a concrete signature so their parameters infer.
fn judge<F>(assert: F, status: u16, value: &Value) -> (Verdict, String)
where
    F: FnOnce(u16, &Value) -> (Verdict, String),
{
    assert(status, value)
}

/// One GET check: transport errors are failures, the closure decides the rest.
macro_rules! check {
    ($rows:ident, $client:expr, $name:literal, $path:expr, $query:expr, $assert:expr) => {{
        let target = $path.to_string();
        let started = Instant::now();
        let (verdict, detail) = match $client.get_query_with_status(&target, $query).await {
            Ok((status, value)) => judge($assert, status, &value),
            Err(error) => (Verdict::Fail, error.to_string()),
        };
        $rows.push(Row {
            name: $name,
            detail,
            verdict,
            ms: started.elapsed().as_millis(),
        });
    }};
}

/// One POST check (CSRF path included).
macro_rules! check_post {
    ($rows:ident, $client:expr, $name:literal, $path:expr, $body:expr, $assert:expr) => {{
        let target = $path.to_string();
        let started = Instant::now();
        let (verdict, detail) = match $client.post_with_status(&target, $body).await {
            Ok((status, value)) => judge($assert, status, &value),
            Err(error) => (Verdict::Fail, error.to_string()),
        };
        $rows.push(Row {
            name: $name,
            detail,
            verdict,
            ms: started.elapsed().as_millis(),
        });
    }};
}

/// A check for endpoints the client does not use in the UI: a 4xx here means the
/// query needs parameters we cannot discover, not that parsing broke.
macro_rules! check_soft {
    ($rows:ident, $client:expr, $name:literal, $path:expr, $query:expr, $assert:expr) => {{
        let target = $path.to_string();
        let started = Instant::now();
        let (verdict, detail) = match $client.get_query_with_status(&target, $query).await {
            Ok((status, value)) => judge($assert, status, &value),
            Err(ApiError::Rejected(status, body)) => (Verdict::Warn, format!("HTTP {status} · {body}")),
            Err(ApiError::NotFound) => {
                (Verdict::Warn, "HTTP 404 · nothing for this id".to_string())
            }
            Err(error) => (Verdict::Fail, error.to_string()),
        };
        $rows.push(Row {
            name: $name,
            detail,
            verdict,
            ms: started.elapsed().as_millis(),
        });
    }};
}

pub fn run() -> i32 {
    let config = crate::config::load();
    let from_env = std::env::var("HEXIUM_COOKIE")
        .ok()
        .map(|value| Config::normalize_cookie(&value))
        .filter(|value| !value.is_empty());
    let source = if from_env.is_some() {
        "HEXIUM_COOKIE"
    } else {
        "config file"
    };
    let Some(cookie) = from_env.or_else(|| config.session_cookie.clone()) else {
        eprintln!("No session cookie found.");
        eprintln!(
            "Set HEXIUM_COOKIE to a .ROBLOSECURITY value and run again, or start the client once and sign in."
        );
        return 2;
    };

    let client = ApiClient::new(&config.origin, Some(&cookie));
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("could not start tokio: {error}");
            return 2;
        }
    };

    let rows = runtime.block_on(run_all(&client));

    println!("hexium client · read endpoint check");
    println!("endpoint   {}", client.origin());
    println!("cookie     {source}");
    println!("user-agent {}\n", crate::api::user_agent());

    for row in &rows {
        let tag = match row.verdict {
            Verdict::Pass => "PASS",
            Verdict::Warn => "WARN",
            Verdict::Fail => "FAIL",
        };
        println!("{tag}  {:<46} {:>5} ms  {}", row.name, row.ms, row.detail);
    }

    let passed = rows.iter().filter(|row| row.verdict == Verdict::Pass).count();
    let warned = rows.iter().filter(|row| row.verdict == Verdict::Warn).count();
    let failed = rows.iter().filter(|row| row.verdict == Verdict::Fail).count();

    println!(
        "\n{passed} passed · {warned} warnings · {failed} failed · {} checks",
        rows.len()
    );

    if failed > 0 {
        println!("\nFailures:");
        for row in rows.iter().filter(|row| row.verdict == Verdict::Fail) {
            println!("  {:<46} {}", row.name, row.detail);
        }
        return 1;
    }
    0
}

async fn run_all(client: &ApiClient) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();

    // -- identity ----------------------------------------------------------
    let me = {
        let started = Instant::now();
        let (verdict, detail, id) =
            match client.get(&p("users", "/v1/users/authenticated")).await {
                Ok(value) => {
                    let user = models::AuthUser::from_value(&value);
                    if user.id == 0 {
                        (
                            Verdict::Fail,
                            format!("no id in the response; keys: {}", keys(&value)),
                            0,
                        )
                    } else {
                        (
                            Verdict::Pass,
                            format!("id={} @{} ({})", user.id, user.name, user.display_name),
                            user.id,
                        )
                    }
                }
                Err(error) => (Verdict::Fail, error.to_string(), 0),
            };
        rows.push(Row {
            name: "users/v1/users/authenticated",
            detail,
            verdict,
            ms: started.elapsed().as_millis(),
        });
        id
    };

    if me == 0 {
        rows.push(Row {
            name: "-- stopped --",
            detail: "the remaining checks all need an authenticated user id".to_string(),
            verdict: Verdict::Fail,
            ms: 0,
        });
        return rows;
    }

    // Everything below is keyed off ids discovered as we go.
    let mut friend = 0u64;
    let mut group = 0u64;
    let mut universe = 0u64;
    let mut place: u64 = 0;
    let mut asset = 0u64;

    // -- users -------------------------------------------------------------
    check!(
        rows, client,
        "users/v1/users/{id}",
        &p("users", &format!("/v1/users/{me}")),
        &[],
        |status, value| {
            let user = models::UserProfile::from_value(value);
            if user.id == 0 {
                fail(status, value)
            } else {
                ok(format!(
                    "HTTP {status} · @{} · joined {}",
                    user.name,
                    first(&user.created)
                ))
            }
        }
    );

    check!(
        rows, client,
        "users/v1/users/{id}/status",
        &p("users", &format!("/v1/users/{me}/status")),
        &[],
        |status, value| {
            let text = models::str_at(value, "status");
            if text.is_empty() {
                warn(format!(
                    "HTTP {status} · status is empty (the account may simply have none)"
                ))
            } else {
                ok(format!("HTTP {status} · {} chars", text.chars().count()))
            }
        }
    );

    check!(
        rows, client,
        "users/v1/users/{id}/username-history",
        &p("users", &format!("/v1/users/{me}/username-history")),
        &[("limit", "10".to_string())],
        |status, value| {
            let names = models::first_array(value, &["data"]);
            ok(format!("HTTP {status} · {} name(s)", names.len()))
        }
    );

    check!(
        rows, client,
        "users/v1/users/star-creator-status",
        &p("users", "/v1/users/star-creator-status"),
        &[],
        |status, value| object_like(status, value, "isStarCreator")
    );

    // -- economy -----------------------------------------------------------
    check!(
        rows, client,
        "economy/v1/users/{id}/currency",
        &p("economy", &format!("/v1/users/{me}/currency")),
        &[],
        |status, value| {
            let currency = models::Currency::from_value(value);
            if currency.robux == 0 && currency.tix == 0 {
                warn(format!(
                    "HTTP {status} · robux=0 tix=0 · keys: {}",
                    keys(value)
                ))
            } else {
                ok(format!(
                    "HTTP {status} · robux={} tix={}",
                    currency.robux, currency.tix
                ))
            }
        }
    );

    // One check per type the site's Money page offers. `adrevenue` is in the site's
    // own picker but the server rejects it, so it lands as a warning.
    check_soft!(
        rows, client,
        "economy/…/transactions · purchase",
        &p("economy", &format!("/v2/users/{me}/transactions")),
        &[("cursor", String::new()), ("transactionType", "purchase".to_string())],
        |status, value| array_like(status, value, &["data"])
    );
    check_soft!(
        rows, client,
        "economy/…/transactions · sale",
        &p("economy", &format!("/v2/users/{me}/transactions")),
        &[("cursor", String::new()), ("transactionType", "sale".to_string())],
        |status, value| array_like(status, value, &["data"])
    );
    check_soft!(
        rows, client,
        "economy/…/transactions · commision",
        &p("economy", &format!("/v2/users/{me}/transactions")),
        &[("cursor", String::new()), ("transactionType", "commision".to_string())],
        |status, value| array_like(status, value, &["data"])
    );
    check_soft!(
        rows, client,
        "economy/…/transactions · adrevenue",
        &p("economy", &format!("/v2/users/{me}/transactions")),
        &[("cursor", String::new()), ("transactionType", "adrevenue".to_string())],
        |status, value| array_like(status, value, &["data"])
    );
    check_soft!(
        rows, client,
        "economy/…/transactions · group-payout",
        &p("economy", &format!("/v2/users/{me}/transactions")),
        &[("cursor", String::new()), ("transactionType", "group-payout".to_string())],
        |status, value| array_like(status, value, &["data"])
    );

    // -- friends -----------------------------------------------------------
    check!(
        rows, client,
        "friends/v1/users/{id}/friends",
        &p("friends", &format!("/v1/users/{me}/friends")),
        &[],
        |status, value| {
            let friends = models::first_array(value, &["data", "friends"]);
            if let Some(entry) = friends.first() {
                friend = models::num_at(entry, "id");
            }
            ok(format!("HTTP {status} · {} friend(s)", friends.len()))
        }
    );

    check!(
        rows, client,
        "friends/v1/user/friend-requests/count",
        &p("friends", "/v1/user/friend-requests/count"),
        &[],
        |status, value| count_like(status, value)
    );

    check!(
        rows, client,
        "friends/v1/users/{id}/followers/count",
        &p("friends", &format!("/v1/users/{me}/followers/count")),
        &[],
        |status, value| count_like(status, value)
    );

    check!(
        rows, client,
        "friends/v1/users/{id}/followings/count",
        &p("friends", &format!("/v1/users/{me}/followings/count")),
        &[],
        |status, value| count_like(status, value)
    );

    check!(
        rows, client,
        "friends/v1/my/friends/requests",
        &p("friends", "/v1/my/friends/requests"),
        &[("limit", "10".to_string())],
        |status, value| array_like(status, value, &["data"])
    );

    if friend == 0 {
        rows.push(skipped(
            "friends/v1/users/{id}/friends/statuses",
            "no friend id to probe",
        ));
        rows.push(skipped(
            "friends/v1/user/following-exists",
            "no friend id to probe",
        ));
    } else {
        check!(
            rows, client,
            "friends/v1/users/{id}/friends/statuses",
            &p("friends", &format!("/v1/users/{me}/friends/statuses")),
            &[("userIds", friend.to_string())],
            |status, value| array_like(status, value, &["data"])
        );

        check_post!(
            rows, client,
            "friends/v1/user/following-exists",
            &p("friends", "/v1/user/following-exists"),
            Some(serde_json::json!({ "targetUserIds": [friend] })),
            |status, value| {
                if value.get("followings").is_some() {
                    ok(format!(
                        "HTTP {status} · {} entries",
                        models::first_array(value, &["followings"]).len()
                    ))
                } else {
                    fail(status, value)
                }
            }
        );
    }

    check!(
        rows, client,
        "privatemessages/v1/messages/unread/count",
        &p("privatemessages", "/v1/messages/unread/count"),
        &[],
        |status, value| count_like(status, value)
    );

    check_soft!(
        rows, client,
        "privatemessages/…/messages · inbox",
        &p("privatemessages", "/v1/messages"),
        &[
            ("messageTab", "inbox".to_string()),
            ("pageSize", "20".to_string()),
            ("pageNumber", "0".to_string()),
        ],
        |status, value| array_like(status, value, &["collection"])
    );
    check_soft!(
        rows, client,
        "privatemessages/…/messages · sent",
        &p("privatemessages", "/v1/messages"),
        &[
            ("messageTab", "sent".to_string()),
            ("pageSize", "20".to_string()),
            ("pageNumber", "0".to_string()),
        ],
        |status, value| array_like(status, value, &["collection"])
    );
    check_soft!(
        rows, client,
        "privatemessages/…/messages · archive",
        &p("privatemessages", "/v1/messages"),
        &[
            ("messageTab", "archive".to_string()),
            ("pageSize", "20".to_string()),
            ("pageNumber", "0".to_string()),
        ],
        |status, value| array_like(status, value, &["collection"])
    );
    check_soft!(
        rows, client,
        "privatemessages/v1/announcements",
        &p("privatemessages", "/v1/announcements"),
        &[],
        |status, value| array_like(status, value, &["collection"])
    );

    // -- chat --------------------------------------------------------------
    check!(
        rows, client,
        "chat/v2/chat-settings",
        &p("chat", "/v2/chat-settings"),
        &[],
        |status, value| match value.get("chatEnabled").and_then(Value::as_bool) {
            Some(enabled) => (Verdict::Pass, format!("HTTP {status} · chatEnabled={enabled}")),
            None => (Verdict::Warn, format!("HTTP {status} · no chatEnabled; keys: {}", keys(value))),
        }
    );
    check!(
        rows, client,
        "chat/v2/get-user-conversations",
        &p("chat", "/v2/get-user-conversations"),
        &[("pageNumber", "1".to_string()), ("pageSize", "100".to_string())],
        |status, value| array_like(status, value, &["data", "conversations"])
    );
    {
        let started = Instant::now();
        let (verdict, detail) = match crate::api::hub::probe(client).await {
            Ok(detail) => (Verdict::Pass, detail),
            Err(error) => (Verdict::Fail, error),
        };
        rows.push(Row { name: "chat hub (SignalR /chat)", detail, verdict, ms: started.elapsed().as_millis() });
    }

    check!(
        rows, client,
        "trades/v1/trades/inbound/count",
        &p("trades", "/v1/trades/inbound/count"),
        &[],
        |status, value| count_like(status, value)
    );

    check_soft!(
        rows, client,
        "trades/v1/trades/inbound",
        &p("trades", "/v1/trades/inbound"),
        &[("cursor", String::new())],
        |status, value| array_like(status, value, &["data"])
    );
    check_soft!(
        rows, client,
        "trades/v1/trades/outbound",
        &p("trades", "/v1/trades/outbound"),
        &[("cursor", String::new())],
        |status, value| array_like(status, value, &["data"])
    );
    check_soft!(
        rows, client,
        "trades/v1/trades/completed",
        &p("trades", "/v1/trades/completed"),
        &[("cursor", String::new())],
        |status, value| array_like(status, value, &["data"])
    );
    check_soft!(
        rows, client,
        "trades/v1/trades/inactive",
        &p("trades", "/v1/trades/inactive"),
        &[("cursor", String::new())],
        |status, value| array_like(status, value, &["data"])
    );

    // Details need a real trade id, so borrow one from the first non-empty list.
    let mut trade_id = 0;
    for tab in ["completed", "inactive", "outbound", "inbound"] {
        if let Ok(page) = endpoints::trades(client, tab, None).await {
            if let Some(trade) = page.items.first() {
                trade_id = trade.id;
                break;
            }
        }
    }
    if trade_id == 0 {
        rows.push(skipped("trades/v1/trades/{id}", "this account has no trades"));
    } else {
        check!(
            rows, client,
            "trades/v1/trades/{id}",
            &p("trades", &format!("/v1/trades/{trade_id}")),
            &[],
            |status, value| object_like(status, value, "offers")
        );
    }


    // -- inventory & avatar ------------------------------------------------
    check!(
        rows, client,
        "inventory/v1/users/{id}/owned-asset-ids",
        &p("inventory", &format!("/v1/users/{me}/owned-asset-ids")),
        &[],
        |status, value| {
            let ids = models::first_array(value, &["assetIds", "data"]);
            if let Some(entry) = ids.first() {
                asset = entry
                    .as_u64()
                    .or_else(|| models::opt_num_at(entry, "assetId"))
                    .unwrap_or(0);
            }
            ok(format!("HTTP {status} · {} asset id(s)", ids.len()))
        }
    );

    check!(
        rows, client,
        "inventory/v1/users/{id}/assets/collectibles",
        &p("inventory", &format!("/v1/users/{me}/assets/collectibles")),
        &[("limit", "50".to_string())],
        |status, value| array_like(status, value, &["data", "items"])
    );

    check!(
        rows, client,
        "avatar/v1/users/{id}/avatar",
        &p("avatar", &format!("/v1/users/{me}/avatar")),
        &[],
        |status, value| {
            let avatar = models::AvatarData::from_value(value);
            if avatar.assets.is_empty() && avatar.scales.is_empty() {
                warn(format!(
                    "HTTP {status} · no assets and no scales · keys: {}",
                    keys(value)
                ))
            } else {
                ok(format!(
                    "HTTP {status} · {} worn asset(s) · {} scale(s)",
                    avatar.assets.len(),
                    avatar.scales.len()
                ))
            }
        }
    );

    check!(
        rows, client,
        "avatar/v1/avatar/accessory-adjustments",
        &p("avatar", "/v1/avatar/accessory-adjustments"),
        &[],
        |status, value| {
            let saved = models::accessory_adjustments(value);
            ok(format!("HTTP {status} · {} saved adjustment(s)", saved.len()))
        }
    );

    // The Toy Store: login only, so a 401 here means the store needs a real session.
    check!(
        rows, client,
        "toys/v1/store (toy store)",
        &p("toys", "/v1/store"),
        &[],
        |status, value| {
            let store = models::toy_store(value);
            if store.boxes.is_empty() && !store.enabled {
                warn(format!(
                    "HTTP {status} · store closed or empty · keys: {}",
                    keys(value)
                ))
            } else {
                ok(format!(
                    "HTTP {status} · {} box(es) · {} owned · revision {} · batches {:?}",
                    store.boxes.len(),
                    store.owned.len(),
                    store.revision,
                    store.batches
                ))
            }
        }
    );

    check!(
        rows, client,
        "toys/v1/recent (toy store)",
        &p("toys", "/v1/recent"),
        &[],
        |status, value| {
            let page = models::toy_recent(value);
            ok(format!("HTTP {status} · {} recent pull(s)", page.items.len()))
        }
    );

    // Referrals: login only, so a 401 here means a referral code needs a real session.
    check!(
        rows, client,
        "develop/v1/referrals/me (referral code)",
        &p("develop", "/v1/referrals/me"),
        &[],
        |status, value| {
            let info = models::referral_info(value);
            if info.code.is_empty() {
                warn(format!(
                    "HTTP {status} · no referral code yet · keys: {}",
                    keys(value)
                ))
            } else {
                ok(format!(
                    "HTTP {status} · code {} · {} signup(s) · {} Robux earned",
                    info.code, info.signups, info.earned_robux
                ))
            }
        }
    );

    // The wardrobe picker's list: the site's own host, not `/apisite`.
    check!(
        rows, client,
        "users/inventory/list-json (wardrobe, hats)",
        "/users/inventory/list-json",
        &[
            ("userId", me.to_string()),
            ("cursor", String::new()),
            ("itemsPerPage", "10".to_string()),
            ("assetTypeId", "8".to_string()),
        ],
        |status, value| {
            let page = models::wear_page(value);
            ok(format!(
                "HTTP {status} · {} hat(s){} · keys: {}",
                page.items.len(),
                if page.next.is_some() { " · more pages" } else { "" },
                keys(value)
            ))
        }
    );

    // -- groups ------------------------------------------------------------
    check!(
        rows, client,
        "groups/v2/users/{id}/groups/roles",
        &p("groups", &format!("/v2/users/{me}/groups/roles")),
        &[],
        |status, value| {
            let groups = models::first_array(value, &["data"]);
            if let Some(entry) = groups.first() {
                let parsed = models::UserGroup::from_value(entry);
                group = parsed.id;
                if parsed.name.is_empty() {
                    return warn(format!(
                        "HTTP {status} · {} entries but no group name · keys: {}",
                        groups.len(),
                        keys(entry)
                    ));
                }
            }
            ok(format!("HTTP {status} · {} group(s)", groups.len()))
        }
    );

    check!(
        rows, client,
        "groups/v1/users/{id}/groups/roles",
        &p("groups", &format!("/v1/users/{me}/groups/roles")),
        &[],
        |status, value| array_like(status, value, &["data"])
    );

    check!(
        rows, client,
        "groups/v1/users/{id}/groups/primary/role",
        &p("groups", &format!("/v1/users/{me}/groups/primary/role")),
        &[],
        |status, value| {
            if value.is_null() {
                ok(format!("HTTP {status} · empty body (204-style answer)"))
            } else {
                ok(format!("HTTP {status} · {}", summarise(value)))
            }
        }
    );

    if group == 0 {
        rows.push(skipped(
            "groups/v1/groups/{id}",
            "this account is in no groups",
        ));
        rows.push(skipped(
            "groups/v1/groups/{id}/roles",
            "this account is in no groups",
        ));
        rows.push(skipped(
            "groups/v2/groups/{id}/wall/posts",
            "this account is in no groups",
        ));
        rows.push(skipped(
            "thumbnails/v1/groups/icons",
            "this account is in no groups",
        ));
    } else {
        check!(
            rows, client,
            "groups/v1/groups/{id}",
            &p("groups", &format!("/v1/groups/{group}")),
            &[],
            |status, value| {
                let info = models::GroupInfo::from_value(value);
                if info.name.is_empty() {
                    fail(status, value)
                } else {
                    ok(format!(
                        "HTTP {status} · {} · {} members",
                        info.name, info.member_count
                    ))
                }
            }
        );

        check!(
            rows, client,
            "groups/v1/groups/{id}/roles",
            &p("groups", &format!("/v1/groups/{group}/roles")),
            &[],
            |status, value| array_like(status, value, &["roles", "data"])
        );

        check!(
            rows, client,
            "groups/v2/groups/{id}/wall/posts",
            &p("groups", &format!("/v2/groups/{group}/wall/posts")),
            &[("limit", "10".to_string()), ("sortOrder", "Desc".to_string())],
            |status, value| array_like(status, value, &["data"])
        );

        check!(
            rows, client,
            "thumbnails/v1/groups/icons",
            &p("thumbnails", "/v1/groups/icons"),
            &[
                ("groupIds", group.to_string()),
                ("size", "150x150".to_string()),
                ("format", "Png".to_string()),
            ],
            |status, value| thumbnail_like(status, value)
        );
    }

    // -- games -------------------------------------------------------------
    check!(
        rows, client,
        "games/v1/games/sorts",
        &p("games", "/v1/games/sorts"),
        &[("gameSortsContext", "GamesDefaultSorts".to_string())],
        |status, value| {
            let sorts = models::first_array(value, &["games", "sorts", "data"]);
            if sorts.is_empty() {
                warn(format!("HTTP {status} · 0 sorts · keys: {}", keys(value)))
            } else {
                ok(format!("HTTP {status} · {} sort(s)", sorts.len()))
            }
        }
    );

    check!(
        rows, client,
        "games/v1/games/list",
        &p("games", "/v1/games/list"),
        &[("maxRows", "10".to_string())],
        |status, value| {
            let games = models::first_array(value, &["games", "data"]);
            if let Some(entry) = games.first() {
                let parsed = models::Game::from_value(entry);
                if parsed.id != 0 {
                    universe = parsed.id;
                }
                place = parsed.place_id.unwrap_or(0);
                if parsed.name.is_empty() {
                    return warn(format!(
                        "HTTP {status} · {} entries but no name · keys: {}",
                        games.len(),
                        keys(entry)
                    ));
                }
            }
            if games.is_empty() {
                warn(format!("HTTP {status} · 0 games · keys: {}", keys(value)))
            } else {
                ok(format!("HTTP {status} · {} game(s)", games.len()))
            }
        }
    );

    // -- playing: everything up to the launch, without launching ---------
    {
        let started = Instant::now();
        let (verdict, detail) = if place == 0 {
            (Verdict::Warn, "skipped · no place id in the game list".to_string())
        } else {
            match client.get_text(obfstr::obfstr!("/game/get-join-script"), &[("placeId", place.to_string())]).await {
                // The URL holds a sign-in ticket: report its shape only.
                Ok(body) => match crate::play::launch_url(&body, place, None) {
                    Ok(url) => {
                        let year = url.split("&year=").nth(1).unwrap_or("?").split('&').next().unwrap_or("?").to_string();
                        let scheme = url.split(':').next().unwrap_or_default().to_string();
                        (Verdict::Pass, format!("{scheme}:// launch URL built · client year {year}"))
                    }
                    Err(error) => (Verdict::Fail, error),
                },
                Err(error) => (Verdict::Fail, error.to_string()),
            }
        };
        rows.push(Row { name: "game/get-join-script", detail, verdict, ms: started.elapsed().as_millis() });
    }
    if place != 0 {
        let started = Instant::now();
        let (verdict, detail) = match endpoints::game_servers(client, place, 0).await {
            Ok(page) => {
                let players: usize = page.servers.iter().map(|server| server.players.len()).sum();
                let faces = page
                    .servers
                    .iter()
                    .flat_map(|server| server.players.iter())
                    .filter(|player| player.headshot.as_deref().is_some_and(|url| url.starts_with("http")))
                    .count();
                (
                    if faces < players { Verdict::Warn } else { Verdict::Pass },
                    format!("{} server(s) of {} · {players} player(s) · {faces} headshot(s)", page.servers.len(), page.total),
                )
            }
            Err(error) => (Verdict::Fail, error.to_string()),
        };
        rows.push(Row { name: "games/getgameinstancesjson", detail, verdict, ms: started.elapsed().as_millis() });
    }
    // -- resellers of one of your limiteds ------------------------------------
    {
        let started = Instant::now();
        let (verdict, detail) = match endpoints::collectibles(client, me).await {
            Ok(items) => match items.iter().max_by_key(|item| item.rap) {
                Some(item) => match endpoints::resellers(client, item.id, None).await {
                    Ok(page) => {
                        let sorted = page.items.windows(2).all(|pair| pair[0].price <= pair[1].price);
                        let serials = page.items.iter().filter(|listing| listing.serial.is_some()).count();
                        (
                            if sorted { Verdict::Pass } else { Verdict::Fail },
                            format!(
                                "{} listing(s){} · {serials} with serials · cheapest first: {sorted}",
                                page.items.len(),
                                if page.next.is_some() { "+" } else { "" }
                            ),
                        )
                    }
                    Err(error) => (Verdict::Fail, error.to_string()),
                },
                None => (Verdict::Warn, "skipped · you own no collectibles to look up".to_string()),
            },
            Err(error) => (Verdict::Warn, format!("skipped · {error}")),
        };
        rows.push(Row { name: "economy/v1/assets/{id}/resellers", detail, verdict, ms: started.elapsed().as_millis() });
    }
    {
        let started = Instant::now();
        let first = endpoints::collectibles(client, me)
            .await
            .ok()
            .and_then(|items| items.iter().max_by_key(|item| item.rap).map(|item| item.id));
        let (verdict, detail) = match first {
            Some(asset) => match endpoints::resale_data(client, asset).await {
                Ok(data) if data.points.is_empty() => (Verdict::Warn, format!("RAP {} · no history points", data.rap)),
                Ok(data) => {
                    let span = match (data.points.first(), data.points.last()) {
                        (Some(first), Some(last)) => format!(
                            "{} to {}",
                            crate::ui::chart::short_date(first.day),
                            crate::ui::chart::short_date(last.day)
                        ),
                        _ => String::new(),
                    };
                    (
                        Verdict::Pass,
                        format!("RAP {} · {} sales · {} day(s) of history, {span}", data.rap, data.sales, data.points.len()),
                    )
                }
                Err(error) => (Verdict::Fail, error.to_string()),
            },
            None => (Verdict::Warn, "skipped · you own no collectibles to look up".to_string()),
        };
        rows.push(Row { name: "economy/v1/assets/{id}/resale-data", detail, verdict, ms: started.elapsed().as_millis() });
    }
    // -- Heximons values (no cookie sent there) ------------------------------
    {
        let started = Instant::now();
        let (verdict, detail) = match crate::values::fetch().await {
            Ok(values) => {
                let valued = values.items.values().filter(|item| item.staff_value.is_some()).count();
                let mine = endpoints::collectibles(client, me).await.unwrap_or_default();
                let tracked = mine.iter().filter(|item| values.get(item.id).is_some()).count();
                (
                    Verdict::Pass,
                    format!(
                        "{} limiteds · {valued} with staff values · {tracked} of your {} collectibles tracked",
                        values.items.len(),
                        mine.len()
                    ),
                )
            }
            Err(error) => (Verdict::Warn, error),
        };
        rows.push(Row { name: "Heximons values", detail, verdict, ms: started.elapsed().as_millis() });
    }
    {
        let started = Instant::now();
        let (verdict, detail) = match crate::values::fetch().await {
            Ok(values) => {
                let priced = values.items.values().filter(|item| item.best_price.is_some()).count();
                let found = crate::values::deals(&values, 20.0, false);
                let staff = found.iter().filter(|deal| deal.staff_valued).count();
                (
                    if priced > 0 { Verdict::Pass } else { Verdict::Warn },
                    format!("{priced} with a best price · {} deal(s) at 20%+ off ({staff} on staff values)", found.len()),
                )
            }
            Err(error) => (Verdict::Warn, error),
        };
        rows.push(Row { name: "Heximons deals", detail, verdict, ms: started.elapsed().as_millis() });
    }
    {
        let started = Instant::now();
        let (verdict, detail) = match crate::values::fetch_player(me).await {
            Ok(Some(stats)) => match (stats.points.first(), stats.latest()) {
                (Some(first), Some(latest)) => (
                    Verdict::Pass,
                    format!(
                        "{} points since {} · value {} · RAP {} · rank {}",
                        stats.points.len(),
                        crate::ui::chart::short_date((first.time / 86_400) as i64),
                        latest.value,
                        latest.rap,
                        stats.rank.map(|rank| format!("#{rank}")).unwrap_or_else(|| "none".to_string())
                    ),
                ),
                _ => (Verdict::Warn, "tracked, but no history yet".to_string()),
            },
            Ok(None) => (Verdict::Warn, "Heximons does not track you yet".to_string()),
            Err(error) => (Verdict::Warn, error),
        };
        rows.push(Row { name: "Heximons player history", detail, verdict, ms: started.elapsed().as_millis() });
    }
    {
        let started = Instant::now();
        let (verdict, detail) = match crate::values::fetch_value_changes().await {
            Ok(changes) => {
                let values = changes.iter().filter(|change| change.kind == 1).count();
                (Verdict::Pass, format!("{} changes · {values} of them values", changes.len()))
            }
            Err(error) => (Verdict::Warn, error),
        };
        rows.push(Row { name: "Heximons value changes", detail, verdict, ms: started.elapsed().as_millis() });
    }
    {
        let started = Instant::now();
        let (verdict, detail) = match crate::values::fetch_market().await {
            Ok(sales) => (Verdict::Pass, format!("{} recent sales", sales.len())),
            Err(error) => (Verdict::Warn, error),
        };
        rows.push(Row { name: "Heximons market activity", detail, verdict, ms: started.elapsed().as_millis() });
    }
    {
        let started = Instant::now();
        let (verdict, detail) = match crate::values::fetch_trade_ads().await {
            Ok(ads) => {
                let wanting = ads.iter().filter(|ad| !ad.request.is_empty()).count();
                (Verdict::Pass, format!("{} ads · {wanting} ask for specific items", ads.len()))
            }
            Err(error) => (Verdict::Warn, error),
        };
        rows.push(Row { name: "Heximons trade ads", detail, verdict, ms: started.elapsed().as_millis() });
    }
    {
        let started = Instant::now();
        let (verdict, detail) = match crate::values::fetch_leaderboard().await {
            Ok(rows) => (
                if rows.len() >= 50 { Verdict::Pass } else { Verdict::Warn },
                format!(
                    "{} ranked · #1 worth {}",
                    rows.len(),
                    rows.first().map(|row| row.value).unwrap_or(0)
                ),
            ),
            Err(error) => (Verdict::Warn, error),
        };
        rows.push(Row { name: "Heximons leaderboard", detail, verdict, ms: started.elapsed().as_millis() });
    }
    {
        let started = Instant::now();
        let (verdict, detail) = match endpoints::collectibles_all(client, me).await {
            Ok(all) => {
                let quick = endpoints::collectibles(client, me).await.map(|items| items.len()).unwrap_or(0);
                (
                    if all.len() >= quick { Verdict::Pass } else { Verdict::Fail },
                    format!("{} collectibles read in full (the quick read sees {quick})", all.len()),
                )
            }
            Err(error) => (Verdict::Fail, error.to_string()),
        };
        rows.push(Row { name: "inventory collectibles (paged)", detail, verdict, ms: started.elapsed().as_millis() });
    }
    {
        // The player filters need these two dates to parse.
        let started = Instant::now();
        let online = endpoints::presence_details(client, &[me])
            .await
            .ok()
            .and_then(|states| states.get(&me).map(|state| state.last_online.clone()))
            .and_then(|last| crate::app::days_since(&last));
        let age = endpoints::user(client, me).await.ok().and_then(|profile| crate::app::days_since(&profile.created));
        let (verdict, detail) = match (online, age) {
            (Some(online), Some(age)) => (Verdict::Pass, format!("you: last online {online} day(s) ago · account {age} day(s) old")),
            _ => (Verdict::Fail, format!("could not read last online ({online:?}) or account age ({age:?})")),
        };
        rows.push(Row { name: "player filter data", detail, verdict, ms: started.elapsed().as_millis() });
    }
    {
        let started = Instant::now();
        let (verdict, detail) = match endpoints::asset_owners(client, 907, 2).await {
            Ok(owners) => (
                if owners.is_empty() { Verdict::Warn } else { Verdict::Pass },
                format!("{} copies listed for item 907 · {} with a serial", owners.len(), owners.iter().filter(|owner| owner.serial.is_some()).count()),
            ),
            Err(error) => (Verdict::Fail, error.to_string()),
        };
        rows.push(Row { name: "inventory/v2/assets/{id}/owners", detail, verdict, ms: started.elapsed().as_millis() });
    }
    rows.push(match crate::play::launcher_registered() {
        Some(command) => Row {
            name: "hexium:// launcher",
            detail: format!("registered · {command}"),
            verdict: Verdict::Pass,
            ms: 0,
        },
        None => Row {
            name: "hexium:// launcher",
            detail: "not registered; play once from hexium.wtf to install it".to_string(),
            verdict: Verdict::Warn,
            ms: 0,
        },
    });

    check!(
        rows, client,
        "games/v2/users/{id}/games",
        &p("games", &format!("/v2/users/{me}/games")),
        &[("limit", "10".to_string())],
        |status, value| array_like(status, value, &["data", "games"])
    );

    // -- catalog -----------------------------------------------------------
    check!(
        rows, client,
        "catalog/v1/search/items",
        &p("catalog", "/v1/search/items"),
        &[
            ("category", "All".to_string()),
            ("limit", "10".to_string()),
        ],
        |status, value| {
            let items = models::first_array(value, &["data"]);
            if let Some(entry) = items.first() {
                let parsed = models::CatalogItem::from_value(entry);
                if parsed.id != 0 {
                    asset = parsed.id;
                }
                if parsed.name.is_empty() {
                    // Expected: search answers with { id, itemType } stubs and the
                    // client hydrates names/prices through items/details.
                    return ok(format!(
                        "HTTP {status} · {} stub(s), names hydrated via items/details",
                        items.len()
                    ));
                }
            }
            if items.is_empty() {
                warn(format!("HTTP {status} · 0 items · keys: {}", keys(value)))
            } else {
                ok(format!("HTTP {status} · {} item(s)", items.len()))
            }
        }
    );

    check!(
        rows, client,
        "catalog/v1/search/navigation-menu-items",
        &p("catalog", "/v1/search/navigation-menu-items"),
        &[],
        |status, value| array_like(status, value, &["categories"])
    );

    if asset == 0 {
        rows.push(skipped(
            "catalog/v1/catalog/items/details",
            "no asset id to look up",
        ));
        rows.push(skipped("thumbnails/v1/assets", "no asset id to look up"));
    } else {
        check_post!(
            rows, client,
            "catalog/v1/catalog/items/details",
            &p("catalog", "/v1/catalog/items/details"),
            Some(serde_json::json!({ "items": [{ "itemType": "Asset", "id": asset }] })),
            |status, value| {
                let items = models::first_array(value, &["data"]);
                if items.is_empty() {
                    warn(format!(
                        "HTTP {status} · nothing for asset {asset} · keys: {}",
                        keys(value)
                    ))
                } else {
                    ok(format!("HTTP {status} · {} detail row(s)", items.len()))
                }
            }
        );

        check!(
            rows, client,
            "thumbnails/v1/assets",
            &p("thumbnails", "/v1/assets"),
            &[
                ("assetIds", asset.to_string()),
                ("size", "150x150".to_string()),
                ("format", "Png".to_string()),
            ],
            |status, value| thumbnail_like(status, value)
        );
    }

    // -- thumbnails --------------------------------------------------------
    check!(
        rows, client,
        "thumbnails/v1/users/avatar-headshot",
        &p("thumbnails", "/v1/users/avatar-headshot"),
        &[
            ("userIds", me.to_string()),
            ("size", "150x150".to_string()),
            ("format", "Png".to_string()),
        ],
        |status, value| thumbnail_like(status, value)
    );

    check!(
        rows, client,
        "thumbnails/v1/users/avatar",
        &p("thumbnails", "/v1/users/avatar"),
        &[
            ("userIds", me.to_string()),
            ("size", "420x420".to_string()),
            ("format", "Png".to_string()),
        ],
        |status, value| thumbnail_like(status, value)
    );

    if universe == 0 {
        rows.push(skipped(
            "thumbnails/v1/games/icons",
            "no universe id to probe",
        ));
    } else {
        check!(
            rows, client,
            "thumbnails/v1/games/icons",
            &p("thumbnails", "/v1/games/icons"),
            &[
                ("universeIds", universe.to_string()),
                ("size", "150x150".to_string()),
                ("format", "Png".to_string()),
            ],
            |status, value| thumbnail_like(status, value)
        );
    }

    // -- account information -----------------------------------------------
    check!(
        rows, client,
        "accountinformation/users/{id}/roblox-badges",
        &p("accountinformation", &format!("/v1/users/{me}/roblox-badges")),
        &[],
        |status, value| array_like(status, value, &["data"])
    );

    check!(
        rows, client,
        "accountinformation/users/{id}/badges",
        &p("accountinformation", &format!("/v1/users/{me}/badges")),
        &[],
        |status, value| array_like(status, value, &["data"])
    );

    check!(
        rows, client,
        "accountinformation/…/promotion-channels",
        &p(
            "accountinformation",
            &format!("/v1/users/{me}/promotion-channels")
        ),
        &[("alwaysReturnUrls", "true".to_string())],
        |status, value| object_like(status, value, "promotionChannelsVisibilityPrivacy")
    );

    check!(
        rows, client,
        "premiumfeatures/…/validate-membership",
        &p("premiumfeatures", &format!("/v1/users/{me}/validate-membership")),
        &[],
        |status, value| ok(format!("HTTP {status} · {}", summarise(value)))
    );

    // -- site meta ---------------------------------------------------------
    check!(
        rows, client,
        "api/alerts/alert-info",
        &p("api", "/alerts/alert-info"),
        &[],
        |status, value| ok(format!("HTTP {status} · {}", summarise(value)))
    );

    check!(
        rows, client,
        "auth/v1/maintenance/status",
        &p("auth", "/v1/maintenance/status"),
        &[],
        |status, value| {
            let on = models::bool_at(value, "isMaintenance") || models::bool_at(value, "maintenance");
            if on {
                warn(format!("HTTP {status} · the site reports maintenance mode"))
            } else {
                ok(format!("HTTP {status} · not in maintenance"))
            }
        }
    );

    check!(
        rows, client,
        "theme/v1/settings",
        &p("theme", "/v1/settings"),
        &[],
        |status, value| object_like(status, value, "modernThemeEnabled")
    );

    check!(
        rows, client,
        "events/v1/events",
        &p("events", "/v1/events"),
        &[],
        |status, value| array_like(status, value, &["data", "events"])
    );

    check!(
        rows, client,
        "events/v1/blogs",
        &p("events", "/v1/blogs"),
        &[],
        |status, value| array_like(status, value, &["data", "blogs"])
    );

    check!(
        rows, client,
        "contests/v1/metadata",
        &p("contests", "/v1/metadata"),
        &[],
        |status, value| ok(format!("HTTP {status} · {}", summarise(value)))
    );

    check!(
        rows, client,
        "develop/v1/place-creation/context",
        &p("develop", "/v1/place-creation/context"),
        &[],
        |status, value| ok(format!("HTTP {status} · {}", summarise(value)))
    );

    if asset == 0 {
        rows.push(skipped("api/v1/items/restrictions", "no asset id to probe"));
    } else {
        check!(
            rows, client,
            "api/v1/items/restrictions",
            &p("api", "/v1/items/restrictions"),
            &[("assetIds", asset.to_string())],
            |status, value| array_like(status, value, &["data"])
        );
    }

    check_soft!(
        rows, client,
        "ads/v1/user-ads/{id}",
        &p("ads", &format!("/v1/user-ads/{me}")),
        &[],
        |status, value| ok(format!("HTTP {status} · {}", summarise(value)))
    );

    check_post!(
        rows, client,
        "presence/v1/presence/users",
        &p("presence", "/v1/presence/users"),
        Some(serde_json::json!({ "userIds": [me] })),
        |status, value| {
            let presences = models::first_array(value, &["userPresences"]);
            if presences.is_empty() {
                warn(format!(
                    "HTTP {status} · no presence rows · keys: {}",
                    keys(value)
                ))
            } else {
                ok(format!("HTTP {status} · {} presence row(s)", presences.len()))
            }
        }
    );

    // -- client pipelines --------------------------------------------------
    // The functions the screens actually call, merges and all. A parser that
    // returns empty rows where the UI needs names shows up here.
    {
        let started = Instant::now();
        let query = endpoints::CatalogQuery::default();
        let (verdict, detail) = match endpoints::catalog_bundle(client, &query).await {
            Ok(bundle) => {
                let named = bundle.items.iter().filter(|item| !item.name.is_empty()).count();
                if bundle.items.is_empty() {
                    warn("no items to hydrate".to_string())
                } else if named == 0 {
                    (
                        Verdict::Fail,
                        format!(
                            "{} item(s) but none named — the details merge is broken",
                            bundle.items.len()
                        ),
                    )
                } else {
                    ok(format!(
                        "{} item(s) · {named} named · more={}",
                        bundle.items.len(),
                        bundle.next.is_some()
                    ))
                }
            }
            Err(error) => (Verdict::Fail, error.to_string()),
        };
        rows.push(Row {
            name: "pipeline · catalog (search+details)",
            detail,
            verdict,
            ms: started.elapsed().as_millis(),
        });
    }

    {
        let started = Instant::now();
        let (verdict, detail) = match endpoints::games_bundle(client, "", "").await {
            Ok(bundle) => {
                let named = bundle.games.iter().filter(|game| !game.name.is_empty()).count();
                let with_icon = bundle
                    .games
                    .iter()
                    .filter(|game| bundle.icons.contains_key(&game.id))
                    .count();
                if bundle.games.is_empty() {
                    warn("no games returned".to_string())
                } else if named == 0 {
                    (
                        Verdict::Fail,
                        format!("{} game(s) but none named", bundle.games.len()),
                    )
                } else {
                    ok(format!(
                        "{} game(s) · {named} named · {with_icon} with icon",
                        bundle.games.len()
                    ))
                }
            }
            Err(error) => (Verdict::Fail, error.to_string()),
        };
        rows.push(Row {
            name: "pipeline · games (list+icons)",
            detail,
            verdict,
            ms: started.elapsed().as_millis(),
        });
    }

    rows
}

// ---------------------------------------------------------------------------
// Assertions
// ---------------------------------------------------------------------------

fn ok(detail: String) -> (Verdict, String) {
    (Verdict::Pass, detail)
}

fn warn(detail: String) -> (Verdict, String) {
    (Verdict::Warn, detail)
}

fn fail(status: u16, value: &Value) -> (Verdict, String) {
    (Verdict::Fail, format!("HTTP {status} · keys: {}", keys(value)))
}

fn array_like(status: u16, value: &Value, keyset: &[&str]) -> (Verdict, String) {
    if value.is_null() {
        return ok(format!("HTTP {status} · empty body"));
    }
    // A bare `[]` is a valid, empty answer.
    if let Some(items) = value.as_array() {
        return ok(format!("HTTP {status} · {} item(s)", items.len()));
    }
    let items = models::first_array(value, keyset);
    if items.is_empty() && !keyset.iter().any(|key| value.get(*key).is_some()) {
        return fail(status, value);
    }
    ok(format!("HTTP {status} · {} item(s)", items.len()))
}

fn object_like(status: u16, value: &Value, expected: &str) -> (Verdict, String) {
    if value.get(expected).is_some() {
        ok(format!("HTTP {status} · has {expected}"))
    } else if value.is_object() {
        warn(format!(
            "HTTP {status} · object without {expected} · keys: {}",
            keys(value)
        ))
    } else {
        fail(status, value)
    }
}

fn count_like(status: u16, value: &Value) -> (Verdict, String) {
    match value.get("count") {
        Some(_) => ok(format!(
            "HTTP {status} · count={}",
            models::num_at(value, "count")
        )),
        None => fail(status, value),
    }
}

fn thumbnail_like(status: u16, value: &Value) -> (Verdict, String) {
    let rows = models::first_array(value, &["data"]);
    let mut with_url = 0;
    for row in rows {
        if !models::str_at(row, "imageUrl").is_empty() {
            with_url += 1;
        }
    }
    if rows.is_empty() {
        warn(format!(
            "HTTP {status} · 0 thumbnails · keys: {}",
            keys(value)
        ))
    } else if with_url == 0 {
        warn(format!(
            "HTTP {status} · {} row(s) but no imageUrl",
            rows.len()
        ))
    } else {
        ok(format!(
            "HTTP {status} · {with_url}/{} with imageUrl",
            rows.len()
        ))
    }
}

fn skipped(name: &'static str, reason: &str) -> Row {
    Row {
        name,
        detail: format!("skipped · {reason}"),
        verdict: Verdict::Warn,
        ms: 0,
    }
}

// ---------------------------------------------------------------------------
// Small formatting helpers
// ---------------------------------------------------------------------------

fn p(namespace: &str, rest: &str) -> String {
    format!("{}{namespace}{rest}", obfstr::obfstr!("/apisite/"))
}

fn keys(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut names: Vec<&str> = map.keys().map(String::as_str).collect();
            names.sort_unstable();
            let shown: Vec<String> = names.iter().take(8).map(|name| name.to_string()).collect();
            if names.len() > shown.len() {
                format!("{}, …", shown.join(", "))
            } else {
                shown.join(", ")
            }
        }
        other => summarise(other),
    }
}

fn summarise(value: &Value) -> String {
    match value {
        Value::Null => "empty".to_string(),
        Value::Bool(flag) => format!("bool {flag}"),
        Value::Number(number) => format!("number {number}"),
        Value::String(text) => format!("string ({} chars)", text.chars().count()),
        Value::Array(items) => format!("array[{}]", items.len()),
        Value::Object(map) => format!("object with {} key(s)", map.len()),
    }
}

fn first(text: &str) -> String {
    text.chars().take(10).collect()
}
