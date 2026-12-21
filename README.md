# hexium-client

A native desktop client for [hexium.wtf](https://hexium.wtf), written in Rust with
[egui](https://github.com/emilk/egui). It talks to the site's own `/apisite/{namespace}{path}`
proxy, the same API the website uses.

Not affiliated with hexium.wtf or Roblox.

## What it does

- **App account**: at start, sign in to your Hexium client account with a username and
  password, or sign up with an invite link from the owner. This is separate from your
  hexium.wtf session cookie. The owner account also gets an **Invites** screen (under App)
  to create single-use invite links, copy them and revoke unused ones.
- **Home**: a dashboard with your balances, what needs answering (messages, friend
  requests, trade offers), friends online and site events.
- **Browse**: games, the catalog (with item details; limiteds show a RAP and sales history chart
  and their resellers, cheapest first, with serials), groups.
- **Play**: the Play button in a game's details fetches a join ticket and starts your
  installed Hexium launcher through `hexium://`, the same way the site does.
  Below it, the game's running servers (players, ping, fps) each have a Join button.
  Friends in a server are outlined and listed; on the Friends screen, friends who are in a
  game have a Join friend button that finds their server and joins it.
- **You**: profile, avatar (body colours from the site's palette), inventory and
  collectibles, money and transaction history.
- **Accessory adjustment**: on the Avatar screen, pick a worn hat or face, neck,
  shoulder, front or back accessory and move, turn or resize it with sliders inside the
  site's limits (-0.5 to 0.5 studs, 45 degrees, 25 on x for front and back accessories,
  75% to 120%), then save it to your account through
  `PUT avatar/v1/avatar/accessory-adjustments`. Adjusted items are marked in the list.
- **Avatar type**: on the Avatar screen, switch your avatar between R6 and R15 through
  `POST avatar/v1/avatar/set-player-avatar-type`.
- **Wear or take off**: on the Avatar screen, pick a kind (clothes, body parts,
  accessories, animations, emotes) to list what you own of that kind, then wear or take
  off any item through `POST avatar/v1/avatar/set-wearing-assets`. The site's limits
  apply (3 hair, 8 other accessories, 8 emotes, one of each other slot), and the dialog
  says what comes off to make room.
- **Toy Store**: boxes with random items on the site's `toys/v1/store` route: price,
  rarity odds, the collector's checklist (✓ for items you own), pack sizes and recent
  pulls. Buying boxes goes through the confirmation dialog, which shows the total price;
  the receipt then reveals the items one card at a time, flags duplicates and shows your
  new balance. Buying is disabled when you already own every item in the box.
- **Referral Codes**: your invite code from `develop/v1/referrals/me`, with its share
  link (`https://hexium.wtf/?ref=<code>`), a Copy link button, and stats for players
  referred and Robux earned. With no code yet, pick one (3–32 letters, numbers, dashes
  or underscores) and claim it behind the confirmation dialog through
  `POST develop/v1/referrals/create`. Recent signups show the player, the date and the
  reward, and link to their profile.
- **Social**: friends and friend requests, messages, trades with full trade details, and
  chat: your conversations and friends to start one with, with new messages and typing
  arriving live over the site's SignalR hub (`/chat`), falling back to polling when the
  hub is down.
  New chat messages that arrive while the client is in the background, or while you
  are on another screen or chat, show as Windows notifications (switchable in Settings).
  On first start the client adds a "hexium client" shortcut to your Start menu (per
  user, no admin) with its own AppUserModelID, so those notifications carry its name and
  icon; `hexium-client --register` does only that step.
- **One window**: launching the client again (from the Start menu, a shortcut, or a
  notification clicked in Action Center) brings the running one to the front instead
  of opening a second copy.
- **Open at sign-in** (Settings > Chat): starts the client hidden in the tray when you log into
  Windows (a per-user `Run` entry with `--minimized`), so chat notifications arrive
  without opening it by hand.
- **Tray icon**: closing the window keeps the client running in the notification area
  (switchable in Settings > Chat). Click the icon to open it; its menu has Open and
  Quit, and its tooltip shows how many chats are unread.
- **Activity notifications**: new inbound trades, friend requests and messages show as
  Windows notifications too (checked once a minute; switchable in Settings > Chat).
- **Writes**, each behind a confirmation dialog that says exactly what will change:
  follow / unfollow, favourite / unfavourite, set your status and description, vote on games, mark messages read or
  unread (or all at once), archive / unarchive messages, send / accept / decline friend requests, unfriend, send private messages
  and replies, send chat messages (starting the conversation if there is none yet), accept / decline / counter inbound trades and send new ones from a
  trade builder (the dialog lists both sides and their RAP totals, with optional Robux on either side), list a collectible for sale, change its price or take it off
  sale (with its RAP and the cheapest other listing, plus its price history chart with your
  price drawn across it).
- **Docked panel**: item, game, group and trade details, the trade builder, the message
  composer and the Sell window open in a panel on the right instead of floating windows,
  one at a time; ✕ or Esc closes it, and each kind remembers its width.
- **Values from [Heximons](https://heximons.lol)**: staff values, demand and trend for
  limiteds, read from its public catalog page every 15 minutes (cached; no cookie or
  account data is sent there). Shown in the catalog, inventory, trades and trade builder.
- **Trade analyzer**: each item's value, demand, trend and a small price-history line;
  a verdict for the whole trade by value and by RAP, with a warning for low-demand items.
- **Watchlist**: watch a limited at a target price and get a notification when its cheapest
  reseller reaches it (checked every 2 minutes). It only alerts; it never buys.
- **Value over time**: your value and RAP history from Heximons (every few minutes since
  it started tracking you), charted on the Inventory screen; the client's own daily record
  is the fallback.
- **Deals**: a Catalog view of limiteds whose cheapest listing is well below their value,
  biggest discount first, with the top rows checked against hexium.wtf's live prices.
- **Heximons on profiles**: value, RAP, rank and a value history chart for any player
  Heximons tracks, and a "View on Heximons" link on limiteds.
- **Trade results**: a notification when a trade you sent is accepted, declined, countered
  or expires.
- **Market** (from Heximons): staff value changes (notified when one hits your items),
  detected sales, trade ads (filter to ads wanting your items; open one straight in the
  trade builder) and the top-100 leaderboard.
- **Deal notifications**: optional, with a minimum discount, staff-valued-only and
  high-demand-only switches; each deal is announced once.
- **Charts**: 1D / 1W / 1M / All ranges with the change over the range.
- **Profit and loss**: what you paid for each collectible (from your purchases) against
  its value now, and a total.
- **Trade helpers** (its own screen in the side menu, under Social): pick what you want, build an offer by hand or
  with Suggest (closest value match), see everyone who owns it, open a trade with one of
  them, or mass-send the offer (after one confirmation listing them, skipping anyone you already
  trade with, with Stop). How many people (1–50, default 10) and the wait between trades
  (10–600 s, default 30) are set in Settings > Mass send.
  Or ask for a **value range**: the helper finds players whose items add up to it (up to four
  items each), lists one proposed trade per player for you to tick or untick, and sends the
  ticked ones the same way.
  Tick **Upgrade** (fewer, better items back) and/or **Downgrade** (more, smaller items back)
  to only get that kind of trade; each proposal is labelled.
  **Who to send to** filters apply to all of it: account age, how long they have held the
  item, online recently, skip people you already sent to (default 7 days), and the order
  (random by default, or newest / longest holders).
- **Auto resale** (Resale bot, under Social): runs while the app is open and, each round,
  reads your collectibles and sets every copy's price to one R$ under the cheapest other
  listing — repricing a copy when someone undercuts it. Never below a floor price, with a
  wait between listings, and an option to leave the Trade bot's kept items alone. Copies
  of yours that are already the cheapest, and items nobody else is selling, are left as
  they are. It only sets prices: it never buys and never takes a copy off sale.
- **Your own values**: set a value on any limited; it replaces Heximons' (or adds one)
  everywhere values are used, and is labelled "Your value".
- **Trade stats** over your last 40 completed trades, and an Owners list on every limited.
- **Keyboard and display**: Ctrl+1–9 screens, Ctrl+F search, Ctrl+R refresh; text size and a
  compact layout in Settings.
- **Releases and updates**: every push to `main` tests and builds one self-contained exe on GitHub
  and publishes it as release `v0.2.<run>`. Release builds check for a newer release at start and
  every six hours, install it next to themselves and run it from the next start (Settings → Updates).
- **Make it yours**: pick an accent colour and background in Settings.

Catalog purchases are deliberately not supported: the site's buy flow includes an
anti-bot proof that a native client would have to fake. Toy Store boxes use the store's
own `toys/v1/buy` call, with one confirmation before anything is sent.

## Build and run

```
cargo build --release
target/release/hexium-client.exe
```

First sign in to your Hexium client account, or sign up with an invite link from the owner
(each link works once). The account token is stored in
`%APPDATA%\hexium-client\config.json`. Then paste your `.ROBLOSECURITY` cookie value for
hexium.wtf. It is stored in the same file (or read from the `HEXIUM_COOKIE` environment
variable) and is only ever sent to hexium.wtf. Never share it: it is your account.

## Account backend

`backend/hexium_auth.py` is a small Python + SQLite backend for the app accounts and
invites. On the Oracle server it runs as a user service (`backend/hexium-auth.service`)
on `127.0.0.1:8790` behind Caddy at `https://hexium-auth.132.145.26.29.sslip.io`.

Create the owner account on the server (it asks for the password twice, hidden):

```
cd ~/hexium-auth
python3 hexium_auth.py create-owner <name>
```

Reset a password with `python3 hexium_auth.py reset-password <name>`. The database is
`~/hexium-auth/data.db`. The client reads the backend URL from `account_server` in its
config file.

## Endpoint check

```
hexium-client --check
```

Calls every read endpoint once with your session and reports what parsed, one line per
endpoint (plus checks that a game's join ticket turns into a launch URL, without launching), plus a live handshake with the chat hub. Exit code 0 means everything passed.

## Layout

- `src/api/` — transport (`mod.rs`: cookies, CSRF retry like the site, no automatic
  retry of writes), the chat hub client (`hub.rs`), endpoint wrappers (`endpoints.rs`) and tolerant models (`models.rs`).
- `src/app.rs` — state, loading, and the write actions with their confirmation flow.
- `src/ui/` — the shell (theme, fonts, navigation, dialogs) and one file per screen.
- `src/account.rs` — client for the account backend (sign in, sign up, invites).
- `src/check.rs` — the `--check` endpoint report.
- `backend/` — account backend (`hexium_auth.py`), SQLite database, service unit.
