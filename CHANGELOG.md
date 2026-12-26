# Changelog

## 1.1.4 (2026-12-26)

- **Jellyfin** in "My sources": sign in to a Jellyfin server (only a sign-in key is kept, not the
  password), browse its libraries with posters, series by season and episode, and its "continue"
  and "next up" lists. Films and episodes play in the built-in player: as they are when Safari's or
  Edge's engine can, otherwise converted by the Jellyfin server itself (nothing to install here).
  The format settings (sound channels, picture size, HEVC) apply.
- Resume works across devices: Quickwatch tells the server where you stopped, and a film started
  on the TV or another Jellyfin app shows up in "Continue watching".
- The global search also looks in your Jellyfin libraries.
- Short videos are no longer marked as finished a minute before their end.

## 1.1.3 (2026-12-26)

- **Windows: services did not load** (blank page). Opening a service created its page from a
  command running on the main thread, which WebView2 never finishes on Windows. These commands now
  run on a worker thread. Tested in a Windows 11 VM: Canal+, Netflix, Prime Video, Disney+,
  france.tv, ARTE and YouTube load; Widevine-protected video plays.
- **Native Windows on ARM build** (Snapdragon PCs, Windows VMs on Apple Silicon) next to x64.
- **Log file** (quickwatch.log in the app's log folder), so problems leave a trace on Windows.
- No console window next to the app on Windows.
- Screen change log: a change is credited to Quickwatch only when it lands on the exact mode
  Quickwatch asked for; anything else (a driver, Windows) is logged as external.

## 1.1.2 (2026-12-26)

- **AVI, MKV, WMV and other formats play in the built-in player**, converted on the fly by
  FFmpeg when it is installed (hardware H.264 encoder on macOS; sound kept, up to 5.1). Jumps
  anywhere in the file work. Without FFmpeg, the player says how to install it (free).
- **Sound that stopped after a jump** in some camera MP4 files: their sound track declares no
  starting point, which Safari's and Edge's engines take literally. Quickwatch now repairs this
  while reading the file (the file itself is not changed).
- **"My sources" comes back where you left it**: same source, folder, tab, category, filter and
  scroll position.
- Community picks: links to the best-of lists of review sites in your languages (AlloCiné,
  SensCritique, Letterboxd, Moviepilot, Filmstarts, SensaCine, FilmAffinity, ComingSoon, MYmovies,
  AdoroCinema, MovieMeter). Their terms do not allow copying these lists, so they open on the site.

## 1.1.1 (2026-12-26)

- **IPTV streams are checked before they are shown.** Adding an M3U playlist opens every stream
  like a player would (playlist, first variant, first video segment); dead channels are hidden,
  and a playlist where nothing answers is not added. The check runs again every 24 hours, and
  "Check again" runs it on demand. Xtream channels are checked as each category opens.
- Streams are requested with the system browser's identity: some servers (Pluto TV) refused the
  app before. On the iptv-org French list, 217 of 246 channels work, against 153 before.
- Resuming a video from a network share after a restart reconnects the share by itself and plays
  at once (it showed "this share is not connected").
- When a stream fails, the player says so in plain words instead of a crossed-out play icon,
  also when the server never answers (after 20 seconds).
- Remaining English error messages in "My sources" are translated.
- `npm run check:sources` checks every built-in data source (services, catalogue, ad-block lists,
  Lemmy communities).

## 1.1.0 (2026-12-25)

- **Video and audio formats**, set once for every service: maximum picture size (480p to 4K),
  dynamic range (SDR, HDR10, HDR10+, Dolby Vision or automatic), allowed video codecs (H.264,
  HEVC, AV1, VP9) and audio format (stereo, 5.1, 7.1, Atmos or automatic). Replaces the two
  "SDR only" / "stereo only" switches; their choice is kept.
- **My sources**: IPTV (Xtream Codes accounts and M3U playlists: live TV, films, series) and
  network shares (SMB, on macOS and Windows), played in a built-in player with resume, or in
  IINA / VLC / mpv for formats web engines cannot decode (MKV, AVI, DTS, TrueHD).
- **VPN / proxy per service** (SOCKS5 or HTTP, e.g. Cloudflare WARP's free local proxy), with a
  test that shows the address and country you appear from. Other services stay direct.
- **14 more services**: Molotov, Pluto TV, TV5MONDEplus, Rakuten TV, MUBI, LaCinetek, Sooner,
  INA madelen, ADN, hayu, Plex, DAZN, RMC Sport, Twitch.
- macOS 14 (Sonoma) or later is now required (needed for per-service proxies).

## 1.0.4 (2026-12-25)

- macOS: no more keychain password window. WebKit kept the key that protects sites' stored
  encryption keys (Netflix uses them) in the login keychain, and macOS asked for the password again
  after every update because apps without an Apple Team ID are trusted per build. Quickwatch now
  gives WebKit that key itself, from a file only you can read in its data folder.

## 1.0.3 (2026-12-25)

- Playback keeps going when Quickwatch is in the background: films start, and ads (france.tv...)
  keep playing, without the window having to stay in front.
- Built-in ad and tracker blocker (EasyList + Peter Lowe's list, about 56 000 servers, updated
  weekly): WebKit content rules on macOS, a WebView2 request filter on Windows. Can be turned off
  per service; off by default for france.tv, TF1+ and M6+, which refuse to play when their ads are
  blocked.
- macOS: when DRM video plays while DisplayLink is running, a banner explains the black picture
  (macOS hides protected video while DisplayLink captures the screen) and can pause DisplayLink.
- macOS: the app is now signed with Quickwatch's own certificate, so the keychain stops asking for
  your password after each update (Netflix waited for that answer before playing).
- Player readout for the playback check: DRM system, frames shown and dropped, recent media events.
- Fixes: no more Continue Watching card named after the service when a page has no title yet;
  "en replay" is no longer shown as an episode title.

## 1.0.2 (2026-12-25)

- macOS: Settings warn when the app is in /Applications, where macOS asks for a password at each
  update; install it in ~/Applications for silent updates.

## 1.0.1 (2026-12-25)

- Less verbose debug log when reading Reddit (only with QW_DEBUG=1).
- First update delivered by the automatic updater.

## 1.0.0 (2026-12-25)

First release, for macOS and Windows.

- All services in one window (Canal+, Netflix, Prime Video, Disney+, HBO Max, Apple TV, Paramount+,
  france.tv, ARTE, TF1+, M6+, YouTube, Crunchyroll, custom sites).
- One search across every service, with direct links.
- IMDb, Rotten Tomatoes and TMDB scores, with a minimum-score filter and sort by score.
- Continue Watching for every service, with resume.
- Recommendations by time of day and day of week; community picks from Reddit and Lemmy in your language.
- Display lock for projectors: exact mode, applied at launch, restored if anything changes it,
  HDR lock and start at login on Windows, SDR-only and stereo-only options, change log, playback check.
- Automatic signed updates.
- English, French, German, Spanish, Italian, Portuguese, Dutch.
