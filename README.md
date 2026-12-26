# Quickwatch

All your streaming services and your own media in one window, for **macOS** and **Windows**.

Quickwatch started as a rebuild of [Wianu](https://github.com/timwehrle/wianu) by Tim Wehrle, a
macOS-only Swift app. It was rewritten with [Tauri 2](https://tauri.app) (Rust + TypeScript) so the
same code runs on macOS and Windows, then extended a lot. The section
[Compared with Wianu](#compared-with-wianu) lists every difference.

## What it does

- **Every service in one place**: Canal+, Netflix, Prime Video, Disney+, HBO Max, Apple TV,
  Paramount+, france.tv, ARTE, TF1+, M6+, YouTube, Crunchyroll, Molotov, Pluto TV, TV5MONDEplus,
  Rakuten TV, MUBI, LaCinetek, Sooner, INA madelen, ADN, hayu, Plex, DAZN, RMC Sport, Twitch,
  plus any site you add. You sign in once in each service; Quickwatch keeps the sessions.
- **Your own media**, in "My sources":
  - **Jellyfin servers**: libraries with posters, series by season and episode, the server's
    "continue" and "next up" lists. Files play as they are when the system's web engine can,
    otherwise the Jellyfin server converts them. The resume point is shared with every other
    Jellyfin app (a film started on the TV can be finished here, and the other way round).
  - **IPTV**: Xtream Codes accounts and M3U playlists. Every stream is checked before it is shown,
    and again every day, so dead channels are hidden.
  - **Network shares** (SMB: a NAS, another computer), reconnected by themselves when you resume a
    file.
  - A built-in player with resume, which converts AVI, MKV, WMV, MPEG-2, AC-3 / DTS sound on the
    fly with FFmpeg when it is installed, and repairs MP4 files whose sound stops after a jump.
    Or open the file in IINA, VLC or mpv.
- **VPN or proxy per service** (SOCKS5 / HTTP, for example Cloudflare WARP's free local proxy).
- **One search across everything**: the services (catalogue data from JustWatch, with links that
  open the title in the right service), your Jellyfin libraries and your history.
- **Scores the services do not show**: IMDb (with vote count), Rotten Tomatoes (Tomatometer,
  Certified Fresh) and TMDB on every poster; filter by a minimum score and sort by score in
  search, recommendations and community picks.
- **Continue Watching for everything**: Quickwatch follows the video that plays in any service,
  IPTV film, shared file or Jellyfin item and lets you resume it from the home page. Services that
  resume by themselves (Netflix, Canal+, Prime Video, Disney+, HBO Max, Apple TV) are reopened on
  the right page; the others are put back at the right second. The Continue Watching rows of
  Netflix, Prime Video, Disney+, HBO Max and Apple TV are also imported (readers from Wianu).
- **Recommendations for the moment**: what you usually watch at this hour and on this day of the
  week (series on weekday evenings, films on Saturday nights...), similar titles, genres you pick
  at that time, typical length, only what is included in your subscriptions.
- **Community picks**: titles people recommend to each other on Reddit and Lemmy, in your language
  (French: r/CineSeries, r/CinemaFrancais, r/france, jlai.lu), matched to the catalogue and to your
  services, plus links to the best-of lists of review sites (AlloCiné, SensCritique, Letterboxd,
  Moviepilot, Filmstarts, SensaCine, FilmAffinity, ComingSoon, MYmovies, AdoroCinema, MovieMeter).
- **Projector and AV receiver friendly**:
  - Quickwatch never changes the display signal while a video plays; full screen is always a
    borderless window (never exclusive full screen).
  - Pick the exact display mode (resolution, refresh rate such as 23.976 / 24 / 50 / 59.94 Hz,
    bit depth), apply it at launch, and lock it: a watchdog checks the display every second and
    puts your mode back if Windows, a driver or another app changes it.
  - Windows: keep HDR on or off, start Quickwatch hidden at login so the lock is always active,
    and one click to turn off the Windows settings that switch the signal by themselves
    (Stream HDR video, automatic video processing, Auto HDR, variable refresh rate).
  - Choose the formats services may send, once for all of them: maximum picture size, dynamic
    range (SDR, HDR10, HDR10+, Dolby Vision), video codecs, and audio (stereo, 5.1, 7.1, Atmos).
    Jellyfin playback follows the same settings.
  - A log of every display change with what was playing and whether Quickwatch or something else
    caused it, and a playback check that shows which DRM modules, codecs and HDR state a service
    page sees.
- **Ad and tracker blocker** (EasyList and Peter Lowe's list, updated weekly), per service.
- **Keeps playing in the background**: videos and ads don't pause when another app is in front.
- **Comes back where you left it**: "My sources" reopens on the same source, folder, category,
  series and scroll position.
- **Automatic, signed updates** that never interrupt a video.
- **7 languages**: English, French, German, Spanish, Italian, Portuguese, Dutch.

## Compared with Wianu

| | Wianu | Quickwatch |
|---|---|---|
| Systems | macOS 26 or later | macOS 14 or later, Windows 11 (x64 and ARM; tested on Windows 11) |
| Code | Swift / SwiftUI, Xcode | Rust + TypeScript / Svelte, Tauri 2 (one code base) |
| Services | Sites you add, with search URLs | 27 services ready to use, plus sites you add |
| Search | Per service or across your services | Across services (JustWatch catalogue), Jellyfin libraries and history |
| Continue Watching | Lists read from 5 services, refreshed by hand | Those lists, plus any video that plays in any service, IPTV, shares and Jellyfin, ranked by time of day |
| Your own media | — | Jellyfin, IPTV (Xtream, M3U), SMB shares, built-in player with on-the-fly conversion |
| Recommendations | — | By time of day and day of week, from your history and subscriptions |
| Community picks | — | Reddit and Lemmy threads in your language, review-site lists |
| Scores | — | IMDb, Rotten Tomatoes, TMDB, with filters and sorting |
| Projector / AV receiver | — | Exact display mode, lock with watchdog, HDR control, format choice, change log |
| Ad blocker | — | EasyList + Peter Lowe, per service |
| VPN / proxy | — | Per service |
| Background playback | — | Videos and ads keep playing when the window is behind |
| Languages | English | 7 languages |
| Updates | Homebrew or new DMG | Automatic and signed, on both systems |
| Analytics | Umami usage events, on by default | None |
| Metadata | Wianu's backend | JustWatch, directly from your computer |
| Watchlist, Letterboxd import | Yes | Not carried over (use the services' own lists) |

Kept from Wianu: the idea of one window for all services, the per-site embedded browser with saved
sign-ins, and the readers that import the Continue Watching rows of Netflix, Prime Video, Disney+,
HBO Max and Apple TV.

## How it is built

One code base for every platform:

- **Rust** for everything that talks to the system: display modes and HDR (CoreGraphics on macOS,
  Win32 DisplayConfig on Windows), the ad blocker, SMB shares (NetFS / WNet), the local media
  server for IPTV, files and Jellyfin, on-the-fly conversion, per-service proxies, updates, the
  log file.
- **TypeScript + Svelte** for the interface, the catalogue, recommendations, IPTV parsing and the
  Jellyfin client. This part has no desktop dependency, so a future web version and mobile apps can
  reuse it.
- **Tauri 2** joins the two with the system's own web engine, without bundling a browser: the
  app is about 15 MB, against 150 MB or more with Electron.

Planned: Android and iOS apps (Tauri 2 builds for both from the same code), and a web version
that keeps everything in the browser.

## Why Tauri

Streaming services need DRM. Each system's own web engine is the one the services support best:
WKWebView on macOS (FairPlay, like Safari) and WebView2 on Windows (Widevine, like Microsoft Edge).
Tauri uses exactly these engines.

## Install

Download the latest release from
[GitHub Releases](https://github.com/PierrickLozach/quickwatch/releases/latest):

- **macOS**: `Quickwatch_x.y.z_universal.dmg`. Put the app in the **Applications folder of your
  home folder** (`~/Applications`), not in `/Applications`: the app has no Apple Developer ID, so
  macOS only lets it update itself silently from your own folder (in `/Applications` it asks for
  your password at each update). It is not notarised by Apple: the first time, right-click the
  app > Open (or run `xattr -dr com.apple.quarantine ~/Applications/Quickwatch.app`).
  Requires macOS 14 (Sonoma) or later.
- **Windows**: `Quickwatch_x.y.z_x64-setup.exe` for Intel and AMD PCs,
  `Quickwatch_x.y.z_arm64-setup.exe` for ARM PCs (Snapdragon, Windows on a Mac). It installs for
  the current user, without admin rights. The installer is not code-signed, so SmartScreen asks
  once: More info > Run anyway. Installing a new version over an older one keeps your settings,
  history and sources.

After that, updates install themselves: on macOS at the next launch, on Windows when you quit the
app or click "Restart now" in the banner (never during a video).

Optional: **FFmpeg** lets the built-in player play AVI, MKV and other formats from shares and IPTV
(`brew install ffmpeg` on macOS, `winget install Gyan.FFmpeg` on Windows). Jellyfin does not need
it: the server converts.

## Development

```bash
npm ci --include=dev
npm run tauri dev           # run
npx vitest run              # interface tests
(cd src-tauri && cargo test)  # native tests (runs the display backend on this machine)
npm run tauri build         # build
```

- Live tests against JustWatch and Lemmy: `QW_LIVE=1 npx vitest run tests/live`.
- Live tests against a Jellyfin server:
  `JELLYFIN_URL=http://host:8096 JELLYFIN_USER=... JELLYFIN_PASS=... npx vitest run tests/jellyfin.test.ts`.
- Check that the built-in data sources still answer: `npm run check:sources`.
- Debug logs: start the app with `QW_DEBUG=1`. A log file is always written to the app's log
  folder (`~/Library/Logs/ch.quickwat.quickwatch/quickwatch.log` on macOS,
  `%LOCALAPPDATA%\ch.quickwat.quickwatch\logs\quickwatch.log` on Windows).
- Windows from a Mac: `cargo xwin build --target x86_64-pc-windows-msvc` (or
  `--cross-compiler clang --target aarch64-pc-windows-msvc` for ARM), then test in a Windows 11
  ARM virtual machine (UTM).

### Releases

Push a tag `vX.Y.Z`: GitHub Actions runs the tests on macOS and Windows, builds the universal macOS
app and the Windows x64 and ARM installers, checks the macOS signature and that the Windows program
is a windowed one, signs the update packages and publishes `latest.json`, which every installed
copy checks every 6 hours. The update signing key is in the repository secrets
`TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; the macOS signing
certificate is in `MACOS_SIGNING_P12` and `MACOS_SIGNING_P12_PASSWORD`.

## Black picture on a Mac with a DisplayLink dock

DisplayLink docks drive their screens by capturing the screen image. While that capture runs,
macOS hides DRM-protected video (Netflix, Canal+, Disney+...) on every screen and in every app:
you hear the sound and see the subtitles over a black picture. Safari and Chrome do the same, and
no app can get around it. Quickwatch shows a banner when this happens and can pause DisplayLink
Manager while you watch. For a permanent fix, connect your screens without DisplayLink (Apple
silicon Pro and Max chips drive several external screens over Thunderbolt or HDMI).

## Privacy

History, settings and sign-ins stay on your computer. There is no account and no analytics.
Quickwatch contacts JustWatch (catalogue), Reddit and Lemmy (public threads), GitHub (updates),
EasyList / Peter Lowe (ad block lists) and the IPTV servers, shares and Jellyfin servers you add.
IPTV and share passwords are stored in a file only your account can read. For Jellyfin only a
sign-in key is kept, never the password, and removing the source signs it out of the server. The
local media server only listens on 127.0.0.1 and needs a random token that changes at every launch.
Service pages cannot call the app: Quickwatch reads their player state itself.

## License

GPL-3.0-or-later, like Wianu. See `LICENSE` and `NOTICE`.
