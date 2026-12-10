# `perp-trader` Feature Roadmap & Component User Flows

Rewrite master roadmap on disk. Every feature across the frontend and backend is listed first, then expressed as concrete **user flows per component** so we can agree on every behavior before writing the full rewrite `.spec` files.

---

## Part 1: Feature Roadmap (What the Product Does)

### Frontend Components
1. **Top Bar (`TopBar`)** — Venue selector (`ALL | KX | CB SIM | KRK SIM`), chart timeframe switcher (`1m | 5m | 15m | 1h | 4h | 1d`, aggregating `5m`/`15m`/`4h` from base bars, with pinned favorites), Chrome-style multi-market tabs (`+`, `×`, middle-click close, `⌘1..9`, `⌘T`), live portfolio telemetry strip (`Equity`, `Available`, `uPnL`, `Margin Ratio`), and `Order` drawer toggle.
2. **Watchlist (`WatchlistPane`)** — Collapsible left market dock (`⌘L`), text search filter, category tabs (`All | ★ Favorites | Crypto | Eq | Open`), sortable columns (`Price`, `24h %`, `Volume`, `Funding`), venue badges, live mark/24h volume/24h % change (250ms coalesced updates), open/closed market dot, star/favorite toggle, click-to-switch active market, and quick link to **Cross-Venue Compare**.
3. **Spotlight Search (`SpotlightModal`)** — Quick market jump (`⌘K` / `⌘P`), autofocus search input, arrow-key navigation (`↑`/`↓`), `Enter` to switch market, `Esc` or backdrop click to dismiss; locks global shortcuts while open.
4. **Zero-Custody Vault & Paper Onboarding (`VaultModal`)** — Tenant workspace ID, Kalshi Ed25519 API key ID + PKCS#8 PEM unlock & verify, RAM-only key custody with instant wipe (`Lock`), 1-click paper venue keygen (`$100k` simulated equity) & paper account reset, Kill Switch re-arm.
5. **Chart Pane & Left Tool Rail (`ChartPane` + `ToolRail`)** — HiDPI Canvas 2D candlestick chart, market telemetry + live funding countdown + OHLCV crosshair HUD, aggregated timeframes (`1m/5m/15m/1h/4h/1d`), Y-axis modes (`Auto`, `Manual`, `Log`, `%`), indicators (`EMA/SMA`, `VWAP`, `Bollinger Bands`, `Volume`, `CVD`, resizable `RSI`/`MACD` & **Funding / Basis / OI** sub-panes), full drawing toolkit (`Inspect`, `Horizontal Line`, `Trendline`, `Ruler / Measure`, `Long/Short R:R Position Tool`, select/move/edit/delete single drawing, `⌘Z`/`⌘⇧Z` undo/redo, per-ticker persistence), right-click chart context menu (`Buy/Sell Limit @ $X`, `Add Alert @ $X`, `Reset View`), draggable **Entry + TP + SL** chart brackets with inline PnL/R-multiple tags and inline `×` cancel, `AutoFollow`/`UserPanned` camera, dock/inspector/theme shortcuts.
6. **Orderbook DOM & Trade Tape (`DomPane`)** — Collapsible dock (`⌘D`), `Book` (L2 depth ladder with cumulative bars & spread) vs `Tape` (live trades + CVD), `TKT` (click-to-ticket) vs `1-CLK` (armed two-step confirmation bar), uncrossed & sequenced book safety trip.
7. **Order Entry Ticket (`TicketPane`)** — Resizable right drawer (`286–460px` drag resizer, double-click reset), compact vault/sync/flatten header, live Bid/Ask/Spread strip, **Margin Mode & Subaccount selector** (`Cross #0..63` vs `Isolated`), **Dynamic Leverage Picker** (side- and notional-tier-aware from `long_leverage_estimates` / `short_leverage_estimates` across `$1k/$10k/$100k/$1M` tiers), **Order Type tabs** (`Limit` vs `Market` bounded-slippage IOC), Long/Short toggle, **Live `Join Bid` / `Join Ask` peg toggle** + customizable tick/bps offset presets, `GTC` / `GTD` (`expiration_time`) / `IOC` / `FOK` + `Reduce-Only` + `Post-Only` + `Cancel-on-Pause` + `STP` (`taker_at_cross | maker`), `Contract` vs `Share Eq` price unit toggle (incorporating `contract_size * underlying_multiplier`), **4 Sizing Modes** (`Risk % / $ Risk`, `Contracts`, `USD Notional`, `Margin $` + `10%/25%/50%/75%/Max` available-balance bar), **Attached Exit Triggers** (`Bracket TP/SL` anchored via `anchor_order_id`, or `Trailing Stop` via `trail_amount` vs `trail_bps`), and **Live Pre-Trade Math Card** (Notional, Required IM, Est. Maker/Taker Fee from `/margin/fee_tiers`, Est. Liquidation Price & distance %, Projected TP/SL PnL & R:R, Available Balance & Notional Limit headroom).
8. **Portfolio Blotter (`BlotterDock`)** — Collapsible bottom drawer (`⌘B`) with 8 tabs:
   - **Positions:** Live mark-to-market table, customizable columns (show/hide, reorder, resize, sort), subaccount (`Cross` vs `Isolated`), liquidation distance, 1-click reduce-only `CLOSE`.
   - **Open Orders:** Working orders table, customizable columns, optimistic `CANCEL` with rollback on reject, amend price/qty.
   - **Exit Triggers:** Active stop-loss/take-profit brackets, create/edit/delete trigger with liquidation-buffer validation.
   - **Fills:** Executed fills history with fees and realized PnL, filter/sort/custom columns.
   - **Performance (Session PnL / Trade Stats):** Realized PnL curve, total fees, net PnL, win rate, profit factor, and per-symbol breakdown derived from fills.
   - **Alerts:** Active & triggered price alerts manager (create, edit, pause/resume, delete, clear history).
   - **SM-ISP (FSM Inspector):** Live state-machine graph viewer showing every backend & frontend FSM's current state and legal transitions.
   - **Audit Log:** Tamper-evident transition history stamped with `SPEC_HASH`.
9. **Cross-Venue Compare (`VenueCompareModal` / Dock)** — Side-by-side matrix for a canonical symbol across `Kalshi`, `Coinbase SIM`, and `Kraken SIM` showing Bid/Ask, Mark, Index, Basis Spread, Funding Rate (annualized + per-interval), and executable Cross-Venue Arb Edge (`bps`), backed by `/api/v1/compare/{symbol}`.
10. **Alerts, Toast Stack & Notification Feed (`NotificationsDrawer`)** — Non-blocking stacked toasts + persistent notification history (order fills, partial fills, triggered price alerts, liquidation/margin warnings, WS reconnects) with unread count and mark-all-read — replacing the single overwriting bottom-bar notice.
11. **Bottom Status Bar (`BottomBar`)** — Live transport status (`WS` / `REST POLL` / `RECONN` / `OFFLINE`), exchange open/closed dot, vault lock button, active ticker/timeframe/invariant badge, notification bell/latest notice, Canvas render latency (`ms`), quick dock toggles, US Eastern clock & equity session (`RTH`/`PRE`/`AH`/`EXT`/`24/7 CRYPTO`).
12. **Settings, Themes & Workspace Layout** — Instant theme switch (`Candle Grid`, `Nord Arctic`, `Obsidian Violet`), persisted dock visibility & widths, customizable table column layouts, dirty-tracked Risk Preferences (`default leverage`, `max order notional`, `1-click confirm`) with Save / Discard.

### Backend, Venues & Simulator Subsystems
11. **Multi-Venue Registry & Market Data Relay** — Venue capabilities (`/api/v1/venues`), cross-venue comparison & arb edge (`/api/v1/compare/{symbol}`), exchange & per-market schedule/halt gates (prevents `409 market_inactive`), sequenced orderbook & candle/funding/trade feeds.
12. **Zero-Custody Auth, Relay WS Bridge & Multi-Tenant Account Engine** — Ed25519 signature verification (never holds private keys), dual-WS bridge with explicit degraded fallback, 4-leg REST reconciliation barrier (`balance?compute_available_balance=true + positions + risk + orders`), subaccount creation & transfers (`/margin/subaccounts/transfer`), per-ticker fee tiers (`/margin/fee_tiers`), in-place order amend/decrease (`/orders/{id}/amend`, `/decrease`), funding history & premium index (`/margin/funding_history`, `/funding_rates/historical`, `/premium_index`), corporate actions & `market_version` guards (`/margin/corporate_actions`), per-tenant kill switch, idempotent order & fill dedup, Kalshi cross-margin 20-bracket cap & isolated-margin resting-close exclusion, exit-trigger IOC re-chaser, durable audit outbox.
13. **Simulated Paper Exchanges & Chaos Harness (`mock-venues`)** — Fake Coinbase & Fake Kraken engines anchored to Kalshi marks (with offline synthetic fallback), simulated matching book, funding TWAP settlement barrier, margin-call/liquidation admission gates, deterministic fault injection (`seq_gap`, `halt`, `exchange_pause`, `drop_user_ws`, `partial_stop`, `funding_spike`, account reset).

---

## Part 2: User Flows by Component

### 1. Top Bar & Multi-Market Tabs (`TopBar`)
1. **Switch venue:** The user clicks `KX`, `CB SIM`, `KRK SIM`, or `ALL` in the top-left venue selector. The watchlist updates to that venue's markets; if the active market is not on that venue, the terminal switches to the venue's default open market and resets market-scoped feeds and drafts.
2. **Switch chart timeframe:** The user clicks `1m`, `5m`, `15m`, `1h`, `4h`, or `1d` (or pins favorite intervals to the topbar). Only the chart candles reload/re-aggregate (with a new epoch) and any active chart drag cancels; the orderbook, funding quote, order ticket draft, and 1-click ladder arming stay untouched.
3. **Open a new market tab:** The user clicks `+` (or presses `⌘T`). A new Chrome-style tab opens and becomes active, keeping its own `(venue, ticker, timeframe)` context.
4. **Switch between tabs:** The user clicks another tab (or presses `⌘1..9`). The terminal atomically switches active venue, ticker, and timeframe to that tab's saved context, reloads chart/funding/DOM feeds with bumped epochs, disarms the 1-click ladder, and clears stale ticket drafts.
5. **Close a tab:** The user clicks `×` (or middle-clicks) on a tab. If more than one tab is open, the tab closes and focus moves cleanly to a valid neighboring tab (the last remaining tab cannot be closed, and the active tab pointer is never invalid).
6. **Check account telemetry at a glance:** While the vault is unlocked, the user glances at the top-right telemetry strip to read live Equity, Available Balance, Unrealized PnL, and Margin Ratio. When the vault is locked, all private telemetry displays `—` (never stale numbers from a previous session).
7. **Toggle Order Entry drawer:** The user clicks the `Order` toggle (or presses `⌘E`) to collapse or expand the right order drawer; the chart canvas automatically resizes to fill the freed space.

### 2. Watchlist (`WatchlistPane`)
1. **Filter markets by text:** The user focuses the Watchlist search input and types a symbol or name (e.g. `BTC` or `NVDA`). While typing, global single-key trading shortcuts (`B`, `S`, `H`, `0`) are suspended; pressing `Esc` or clicking away blurs the input and restores shortcuts.
2. **Filter, star & sort markets:** The user clicks `All`, `★ Favorites`, `Crypto`, `Eq`, or `Open`, stars/unstars favorite markets (persisted locally), and clicks column headers to sort by `Price`, `24h %`, `Volume`, or `Funding Rate`. The header count updates immediately.
3. **Inspect live prices and 24h changes:** The user scans the watchlist rows showing open/closed status dot, venue badge, price (formatted to tick precision), 24h volume, and 24h % change — updated smoothly on coalesced 250ms batches without freezing input.
4. **Open Cross-Venue Compare:** The user clicks the compare icon on a symbol (e.g. `BTC-PERP` or `NVDA-PERP`) to open the side-by-side multi-venue Bid/Ask, Funding, Basis, and Arb Edge matrix.
5. **Switch active market from Watchlist:** The user clicks a market row. The active tab updates to that market's venue and ticker, all feeds reload with fresh epochs, and stale drafts/drags/arming reset cleanly.
6. **Collapse/reopen Watchlist:** The user clicks `×` or presses `⌘L` to hide or show the Watchlist dock.

### 3. Spotlight Quick Search (`SpotlightModal`)
1. **Open Spotlight:** The user presses `⌘K` (or clicks the search icon on the left tool rail). Spotlight opens, locks global shortcuts, cancels any active pointer drag, disarms the 1-click ladder, and auto-focuses the search box.
2. **Search and jump by keyboard:** The user types a partial ticker, venue badge, or asset name, uses `↑`/`↓` to highlight a market, and presses `Enter`. Spotlight closes, restores shortcuts, and switches the active tab to the selected market.
3. **Dismiss without switching:** The user presses `Esc` or clicks the backdrop. Spotlight closes and clears its query without changing the active market.

### 4. Zero-Custody Vault & Paper Onboarding (`VaultModal`)
1. **Open Vault modal:** The user clicks `Unlock` in the Order Drawer, the Vault status button in the bottom bar, or the vault rail icon. The Vault modal opens (closing any other open modal/popover), cancels drags, and disarms the 1-click ladder.
2. **Unlock Kalshi Demo with local Ed25519 key:** The user enters their Tenant ID, Kalshi API Key ID, and PKCS#8 PEM private key and clicks `Verify & Unlock`. The key stays in local WASM memory, signs a verification check against `/margin/enabled`, upgrades the venue link to authenticated live WS, triggers a full account reconciliation, and closes the modal. If verification fails, the user stays in the modal with an actionable error.
3. **Quick-connect to a paper venue (`CB SIM` / `KRK SIM`):** On a simulated venue, the user clicks `Generate Paper Key & Connect ($100k)`. WASM generates an ephemeral Ed25519 keypair, registers only the public key on the paper venue, unlocks the vault, and reconciles the `$100,000` paper account.
4. **Reset paper account:** On a simulated venue, the user clicks `Reset $100k`. The paper venue resets balance, positions, and open orders back to `$100,000`, and the blotter/telemetry refresh.
5. **Lock & wipe vault:** The user clicks `Lock` in the Order Drawer. Private key bytes are zeroized from WASM memory, the private WS link drops to public browsing, 1-click ladder disarms, any active ticket/trigger draft clears, and private margin telemetry hides.
6. **Re-arm Kill Switch:** After a drawdown or reconciliation anomaly trips the Kill Switch, the user opens the Vault modal and clicks `Re-Arm Kill Switch` to re-enable order submission once they have verified their account is flat/safe.

### 5. Chart Pane & Left Tool Rail (`ChartPane` + `ToolRail`)
1. **Read market header & crosshair OHLCV:** The user moves the mouse over the chart. The top HUD updates with the hovered bar's Open/High/Low/Close/Volume, current funding rate, and countdown timer to next funding settlement.
2. **Pan historical candles & snap back:** The user drags horizontally across the chart to inspect earlier bars. The camera switches from `AutoFollow` to `UserPanned` so incoming live ticks do not yank the view back. When finished, the user clicks `Snap to Live` (or presses `0`) to return to `AutoFollow` and auto Y-scale.
3. **Zoom chart:** The user scrolls the mouse wheel or clicks `+`/`−` on the tool rail (or presses `+`/`-`). Visible bar count stays clamped within `[min_bars, max_bars]`.
4. **Scale Y-axis (`Auto`, `Manual`, `Log`, `%`):** The user drags vertically on the right price axis to stretch or compress the price range (`ManualScale`), or toggles `Log` / `%` scale on the price-axis footer. Double-clicking the Y-axis or clicking `Snap to Live` restores `AutoScale`.
5. **Configure chart indicators & sub-panes:** The user opens the Indicators picker on the chart header, adds or toggles overlays (`EMA`, `SMA`, `VWAP`, `Bollinger Bands`, `Volume`, `CVD`) and lower sub-panes (`RSI`, `MACD`, **Historical Funding Rate**, **Mark-Index Basis Spread**, **Open Interest**), edits indicator parameters (e.g. EMA length), resizes sub-pane heights, or removes an indicator.
6. **Draw, edit & undo/redo chart annotations:** The user picks a tool on the left rail (`Horizontal Line`, `Trendline`, `Ruler / Measure`, or `Long/Short R:R Position Tool`) and clicks/drags on the chart:
   - **Ruler / Measure:** Measures `Δ$`, `Δ%`, bar count, and elapsed time between two points, clearing on `Esc`.
   - **Long/Short R:R Position Tool:** Places entry, stop-loss, and take-profit handles on the chart showing live Risk:Reward ratio; clicking `Send to Ticket` populates the Order Entry drawer with those exact prices and re-runs validation.
   - **Single-object editing & persistence:** The user clicks an existing drawing to select it, drags anchor points to move it, edits its color/label, deletes that single drawing (`Del`/`Backspace`), or presses `⌘Z` / `⌘⇧Z` to undo/redo. Drawings persist per `(venue, ticker)` across tab switches.
7. **Right-click chart context menu:** The user right-clicks any price level on the chart to open a transient context menu (`Buy Limit @ $X`, `Sell Limit @ $X`, `Add Alert @ $X`, `Add HLine @ $X`, `Reset View`). Clicking an action executes it and dismisses the menu; clicking outside, pressing `Esc`, or opening a modal dismisses it cleanly.
8. **Drag Entry, Take-Profit & Stop-Loss brackets directly on the chart:** While no modal is open and the chart is live, the user grabs an order, TP, or SL bracket line on the chart and drags it to a new tick-snapped price while watching live projected PnL and R-multiple update on the tag. Releasing opens a confirmation step (`PendingLineConfirm`); confirming updates the ticket draft or amends the live order/trigger; clicking the inline `×` on a working order/trigger line triggers an optimistic cancel; pressing `Esc` or opening a modal cancels the drag without mutating any order.

### 6. Orderbook DOM & Trade Tape (`DomPane`)
1. **Inspect L2 depth & spread:** The user opens the `Book` tab to view top bids/asks with cumulative depth bars, mid price, and live spread in bps. If the book detects a crossed top-of-book or WS sequence gap, it displays a stale/resyncing indicator, automatically disarms 1-click trading, and fetches a fresh snapshot.
2. **Populate ticket from DOM (`TKT` mode):** In default `TKT` mode, the user clicks any bid or ask price level. The Order Entry ticket populates that side and price (in the active Contract or Share Eq display unit) and immediately re-runs ticket validation.
3. **Arm and trade via 1-click ladder (`1-CLK` mode):** When the vault is unlocked and the book is live WS-synced, the user toggles `TKT` -> `1-CLK` (`Armed`). Clicking a price level opens an inline confirmation bar (`BUY @ $X? [Fill] [×]`). Clicking `Fill` executes/populates cleanly; clicking `×`, switching markets, opening a modal, locking the vault, or hitting a stale book immediately disarms the ladder.
4. **Watch live trade tape & CVD:** The user switches the DOM dock to `Tape` to stream executed trades with aggressor side and signed cumulative volume delta (CVD).

### 7. Order Entry Ticket Drawer (`TicketPane` — Kalshi Pro Parity)
1. **Resize drawer:** The user drags the left 5px resizer handle of the Order Entry drawer to widen or narrow it within `[286px, 460px]`; double-clicking resets to default width (`316px`). No chart drag can run simultaneously while resizing.
2. **Choose margin mode, subaccount & side-aware leverage:** The user selects **Cross** (subaccount `#0` or `#1..63`) or **Isolated** (market's ring-fenced subaccount `#64..4095`), picks `BUY · LONG` or `SELL · SHORT`, and adjusts leverage via slider or quick chips (`1x | 2x | 3x | Max`). The max leverage ceiling updates dynamically from Kalshi's side-specific notional buckets (`long_leverage_estimates` vs `short_leverage_estimates` across `$1k / $10k / $100k / $1M`). If the user needs collateral in a subaccount, they open the Subaccount Transfer modal to move cash between subaccounts.
3. **Pick Order Type (`Limit` vs `Market`) & execution flags:**
   - **Limit:** User sets `GTC`, `GTD` (with expiration), `IOC`, or `FOK`, plus optional `Post-Only` (auto-locks `GTC`, disables `Reduce-Only`), `Reduce-Only` (auto-locks `IOC` or `FOK` per Kalshi law), `Cancel on Pause`, and `STP` (`taker_at_cross | maker`).
   - **Market (Bounded-Slippage IOC):** Because Kalshi `/margin/orders` has no native market order, the user chooses a slippage cap (`0.1% | 0.5% | 1% | Custom`) and the ticket computes a tick-snapped aggressive IOC limit price from live best bid/ask.
4. **Set price with Live `Join Bid`/`Join Ask` peg or Unit toggle:** The user toggles `Contract` vs `Share Eq` price display (converting via `contract_size * underlying_multiplier`), types a price, steps by tick (`−`/`+`), clicks customizable offset chips (`-5t`, `-1t`, `+1t`, `+5t`), or toggles **`JOIN BID` / `JOIN ASK` / `MID`** so the limit price tracks live top-of-book dynamically until submission (typing manually detaches the peg).
5. **Size the position (4 linked modes):** The user picks `Risk % / $ Risk` (auto-sizes contracts from stop distance so loss at SL `<= $R`), `Contracts`, `USD Notional`, or `Margin $` (with a `10% | 25% | 50% | 75% | Max` available-balance bar). Quantities automatically snap to `minimum_quantity` and whole contracts when `fractional_trading_enabled == false`.
6. **Attach Exit Triggers (Bracket TP/SL or Trailing Stop):** The user optionally enables **TP/SL Bracket** (setting Stop Loss and/or Take Profit via price, `%`, or chart R:R tool — attached via `anchor_order_id` so it stays `pending_on_entry` until fill) OR **Trailing Stop** (mutually exclusive `trail_amount` in `$` vs `trail_bps` `1..=9999`). Every edit immediately re-validates tick alignment, stop/TP direction, and liquidation clearance (`400 stop_loss_past_liquidation` guard).
7. **Inspect live pre-trade math & risk card:** Before clicking Submit, the user reviews live fixed-point calculations: Order Notional, Required Initial Margin (IM), Allocated Margin, Maintenance Margin (MM), Est. Fee (exact Maker vs Taker rate from `/margin/fee_tiers`), Resulting Leverage, Est. Liquidation Price & distance `%` (or `"Portfolio Hedged"` when `is_portfolio`), Max Profit / Max Loss / R:R, and Remaining Available Balance & Account/Market Notional Limit headroom.
8. **Submit validated order (at-most-once):** Once `Valid`, vault `Unlocked`, market tradable (`TradingOpen && ActiveOpen`), and no modal open, the user clicks Submit. The ticket locks into `Submitting` (preventing double-submit), signs locally in WASM with current `market_version`, dispatches via relay, and attaches anchored exit triggers if configured. On reject, the user's draft stays intact with the exact rejection reason.
9. **Quick account actions in ticket header:** The user clicks `Sync` (4-leg reconcile), `Lock` / `Unlock` (vault custody), or `Flat` (emergency flatten confirmation).

### 8. Portfolio Blotter (`BlotterDock`)
1. **Positions — inspect open positions:** The user opens the `Positions` tab and checks each position's market, subaccount (`Cross` / `Isolated`), side (`LONG` / `SHORT`), size, entry price, live mark price, estimated liquidation price, margin used, fees, and live mark-to-market unrealized PnL.
2. **Positions — customize table columns:** The user opens the Positions column customizer, toggles columns on/off, reorders or resizes columns, and sorts by a column (e.g. Unrealized PnL or Size) until they are happy; the layout persists across refreshes and can be reset to defaults.
3. **Positions — close a position:** The user clicks `CLOSE` on a position row. For isolated subaccounts, the terminal verifies no conflicting resting close exists; it either loads a pre-filled reduce-only IOC close ticket or executes via a two-step confirmation so the user cannot accidentally flip sides.
4. **Open Orders — inspect & customize columns:** The user opens the `Open Orders` tab, checks working price, filled vs remaining quantity, TIF, and status, and optionally sorts or customizes visible columns.
5. **Open Orders — cancel an order optimistically:** The user clicks `CANCEL` on a working order. The row immediately locks into a pending-cancel state (preventing duplicate clicks), signs and sends the cancel, and either removes the row on confirm or rolls the row back cleanly with an error notice if the cancel fails or the order already filled.
6. **Exit Triggers — inspect, create, edit & delete stops:** The user opens the `Exit Triggers` tab to inspect active protective stops/brackets (capped at 20 per position on Kalshi cross-margin, blocked on isolated positions with a resting close). The user opens the trigger editor, edits stop price/qty, validates liquidation clearance, and saves or discards changes.
7. **Fills — review execution history:** The user opens the `Fills` tab to inspect executed fills, fill prices, sizes, fees, timestamps, and realized PnL, with filtering/sorting and column customization.
8. **Performance — inspect Session PnL & Trade Stats:** The user opens the `Performance` tab to view their cumulative realized PnL curve, total fees paid, net PnL, win rate, profit factor, average win/loss, and per-symbol PnL breakdown derived from fills (filterable by session / 24h / 7d / all).
9. **Alerts — manage price alerts:** The user opens the `Alerts` tab (or adds an alert from the chart right-click menu / price-axis `+` button), sets condition (`Crossing`, `Crossing Up`, `Crossing Down`) and trigger mode (`Once` vs `Every Time`), and pauses, resumes, edits, or deletes active alerts. When live price satisfies an active alert, it fires a toast notification, logs to the notification history, and transitions `Once` alerts to `Triggered`.
10. **SM-ISP (Live FSM Inspector):** The user opens the `SM-ISP` tab (or clicks the rail inspector icon), picks any backend or frontend state machine, and inspects its live current state, transition graph, and invariant health.
11. **Audit Log:** The user opens the `Audit Log` tab to review chronological state transitions stamped with `SPEC_HASH`, machine name, previous state, event, and next state.
12. **Emergency Flatten All:** The user triggers `Flat` (from ticket header or tool rail). A two-phase confirmation modal (`ConfirmFlatten`) opens, locking shortcuts and requiring explicit confirmation before cancelling all working orders and submitting reduce-only closes across open positions.

### 9. Cross-Venue Compare (`VenueCompareModal` / Dock)
1. **Compare a symbol across venues:** The user clicks the compare button on a watchlist row or opens Cross-Venue Compare from the top bar / Spotlight. The view queries `/api/v1/compare/{symbol}` and displays `Kalshi`, `Coinbase SIM`, and `Kraken SIM` side-by-side with live Bid, Ask, Mark, Index, Basis (`bps`), Funding Rate (interval & annualized), and executable Cross-Venue Arb Edge (`bps`).
2. **Jump to best venue:** The user clicks a venue row in the compare matrix to switch the active tab directly to that venue's contract and chart.

### 10. Notifications & Activity Feed (`NotificationsDrawer`)
1. **Receive non-blocking stacked toasts:** When an order fills, partially fills, gets rejected, a price alert triggers, margin enters `Warning`/`Critical`, or WS reconnects, a severity-tagged toast appears without overwriting prior events or blocking chart interaction.
2. **Review & clear notification history:** The user clicks the notification bell (with unread badge) in the bottom bar to open the Notification Feed, inspect chronological events, click a notification to jump to the relevant market/tab, or mark all as read.

### 11. Bottom Status Bar (`BottomBar`)
1. **Check live connectivity & exchange health:** The user glances at the bottom-left status dots to see active transport (`WS` / `REST POLL` / `RECONN #N` / `OFFLINE`), exchange status (`OPEN` / `CLSD`), vault lock state, active market breadcrumb, and `INV OK` / `INV ERR` invariant indicator.
2. **Open notifications from latest status:** The user sees the latest event summary + unread bell badge in the bottom bar and clicks it to inspect full notification history.
3. **Monitor render performance & session clock:** The user checks the bottom-right Canvas frame render time (`ms`), toggles docks (`Map`, `DOM`, `POS`, `ISP`), and reads the live US Eastern time and market session badge (`RTH`, `PRE`, `AH`, `EXT`, `24/7 CRYPTO`).

### 12. Workspace Layout, Keyboard Shortcuts, Themes & Risk Settings
1. **Use global keyboard shortcuts safely:** While `Canvas` has focus (no modal open, no text input focused), the user uses shortcuts (`⌘K` Spotlight, `⌘T` new tab, `⌘1..9` switch tab, `⌘L`/`⌘D`/`⌘E`/`⌘B` toggle docks, `H` HLine, `+`/`-`/`0` chart zoom/snap, `Esc` cancel tool/drag). None of these ever fire accidentally while typing in a form or inside a modal.
2. **Switch theme:** The user cycles themes (`Candle Grid`, `Nord Arctic`, `Obsidian Violet`) from the tool rail or settings. The DOM theme attribute and Canvas 2D palette update immediately and persist locally.
3. **Edit Risk Settings:** The user opens the Risk Settings modal, edits default leverage, max order notional cap, or 1-click confirmation preference (`Clean -> Dirty`). Clicking `Discard` restores saved values; clicking `Save` validates and persists (requiring an unlocked vault for account-scoped limits) or surfaces an error without losing the draft.

### 13. Backend Relay, Venues & Paper Simulator Flows (Supporting Every UI Flow)
1. **Pre-trade tradability & risk gating:** Before any order leaves the relay, the backend verifies exchange status (`TradingOpen`), market schedule/halt (`ActiveOpen`), venue routing (`Executable`), kill switch (`Armed`), idempotency key uniqueness, tick/qty/notional/liquidation rules, and isolated/cross bracket rules.
2. **Order ack timeout & fill/cancel races:** If a venue times out on order submission, the order enters `Unknown` and triggers reconciliation before retrying or cancelling; if a fill arrives while `Cancelling`, the order settles cleanly into `Filled`.
3. **Stop-loss exit trigger IOC re-chasing:** When an exchange exit trigger fires a reduce-only IOC order that partially fills or misses, the backend automatically chases the remaining quantity (`ChasingFlat`) with stepped slippage limits up to `max_steps`, escalating to `ManualIntervention` if exhausted.
4. **4-leg reconciliation barrier on connect & WS drop:** Whenever the private user WS connects, drops, or the user clicks `Sync`, the relay fetches `balance`, `positions`, `risk`, and `orders` — marking the account `Synced` only when all 4 legs succeed (preventing half-updated margin/liquidation displays).
5. **Multi-venue paper simulation & chaos drills:** On `CB SIM` and `KRK SIM`, the paper matching engine anchors index prices to Kalshi (falling back to deterministic offline ticks), enforces uncrossed books and atomic funding settlement pauses, and lets operators inject controlled faults (`seq_gap`, `halt`, `exchange_pause`, `drop_user_ws`, `partial_stop`, `funding_spike`) to verify end-to-end recovery.

---

## Part 3: Authoritative Kalshi Perps Order Ticket & Leverage Math

Verified directly against Kalshi `/margin` OpenAPI (`MarginMarket`, `GetMarginRiskParametersResponse`, `GetMarginBalanceResponse`, `GetMarginRiskResponse`, `GetMarginFeeTiersResponse`, `CreateMarginOrderRequest`, `SetCrossExitTriggerRequest`) and Kalshi Pro docs. All calculations execute in exact fixed-point integer arithmetic (`PriceMicros = 10^-6`, `QtyCenti = 10^-2`, `NotionalMicros = i128`).

### 1. Contract Price Scaling (Prevent 50x / Multiplier Bugs)
- Wire order prices are **always per contract**, never per underlying share:
  - `contract_px = underlying_px * underlying_multiplier * contract_size`
  - `underlying_px = contract_px / (underlying_multiplier * contract_size)`
- Empty-ask sentinel guard: ignore `ask >= 900_000_000_000_000` or `ask_size_fp == 0` / `bid_size_fp == 0` (Kalshi returns `922337203685477.5807` on empty asks).

### 2. Side- & Size-Tiered Leverage & Margin Requirements
- **Max leverage is NOT constant:** Read `long_leverage_estimates` (for bids) and `short_leverage_estimates` (for asks) keyed by notional bucket (`$1k`, `$10k`, `$100k`, `$1M`); select the conservative ceiling bucket for the proposed order notional (`leverage` decreases as notional grows).
- **Order Notional:** `notional = ceil(qty_centi * entry_contract_px / 100)`.
- **Required Initial Margin (IM):** `min_im = ceil(notional / max_side_tier_leverage)`.
- **Allocated Margin:**
  - *Cross mode:* `required_margin = min_im` (pooled from subaccount `available_balance = account_equity - initial_margin - resting_orders_margin`, fetched with `?compute_available_balance=true`).
  - *Isolated mode (target leverage `L <= max_side_tier_leverage`):* `allocated_margin = max(min_im, ceil(notional / L))`.
- **Maintenance Margin (MM):** From `/margin/risk_parameters`: `IM = MM * initial_margin_multiplier[ticker]`, so `mm_required = ceil(min_im / initial_margin_multiplier[ticker])` and `mm_rate = (1 / max_side_tier_leverage) / initial_margin_multiplier[ticker]`.
- **Estimated Trade Fee:** From `/margin/fee_tiers`: `fee_rate = maker_fee_rates[ticker]` if `post_only`, else `taker_fee_rates[ticker]`; `est_fee = ceil(notional * fee_rate)`.
- **Total Upfront Cost Check:** `allocated_margin + est_fee <= available_balance`, AND `notional_used + notional <= min(effective_account_notional_limit, market_notional_limit)`.

### 3. Position Sizing Formulas (All 4 Ticket Modes)
All outputs snap down to `tick_size` / `minimum_quantity` and whole contracts (`qty_centi % 100 == 0`) whenever `fractional_trading_enabled == false`:
1. **Contracts:** `Q = input_qty`.
2. **USD Notional:** `Q = floor(target_notional / entry_contract_px)`.
3. **Margin $ (or `%` of Available Balance at leverage `L`):** `Q = floor((target_margin * L) / entry_contract_px)` (accounting for `est_fee` so `margin + fee <= available_balance`).
4. **Dollar Risk / Account Risk `%` (with Stop-Loss):** `Q = floor(max_dollar_risk / |entry_contract_px - stop_contract_px|)`; capped by available margin and notional risk limits.

### 4. Estimated Liquidation Price & Stop Clearance
Let `M` be `allocated_margin` (Isolated) or `subaccount_equity - other_positions_mm` (Cross single-position preview), and `mm_rate` be the maintenance margin fraction:
- **Long est. liquidation price:** `liq_long = (entry_px - M / Q) / (1 - mm_rate)` (clamped `>= 0`).
- **Short est. liquidation price:** `liq_short = (entry_px + M / Q) / (1 + mm_rate)`.
- **Portfolio-hedged cross positions (`is_portfolio == true`):** Report `"Portfolio Hedged"` for single-position liq price and rely on `GET /margin/risk` account-level `account_leverage` (`total_position_notional / total_maintenance_margin`) and `margin_ratio` vs `queue_entry_margin_ratio_threshold` / `liquidation_margin_ratio_threshold`.
- **Stop-Loss Liquidation Guard (prevents `400 stop_loss_past_liquidation`):**
  - Long: `stop_px > liq_px * (1 + liq_buffer_bps / 10_000)`
  - Short: `stop_px * (1 + liq_buffer_bps / 10_000) < liq_px`

### 5. Kalshi Order & Exit Trigger Hard Laws
- `reduce_only == true` requires `time_in_force` in `{immediate_or_cancel, fill_or_kill}`.
- `post_only == true` requires `good_till_canceled` and `reduce_only == false`.
- `Market` ticket submits bounded-slippage `immediate_or_cancel` limit (`ask * (1 + slippage)` for buy, `bid * (1 - slippage)` for sell, tick-snapped).
- Exit Trigger `bracket` (`stop_loss_price` / `take_profit_price`) and `trailing` (`trail_amount` XOR `trail_bps` in `1..=9999`) are mutually exclusive; `anchor_order_id` requires `client_trigger_id` and is mutually exclusive with `count`.
- Cross positions allow up to 20 exit-trigger brackets; isolated positions reject exit triggers while a resting close order exists (`400 close_order_blocks_exit_trigger`).
- Always pass `market_version` from `MarginMarket` so orders reject safely across corporate actions/stock splits (`409 market_version_mismatch`).

---

## Next Step (After Reviewing These Flows)

Once you confirm or tweak any flows above (add missing ones, cut ones you don't want), we will map each approved flow into clean, verified `.spec` modules before touching any rewrite code.
