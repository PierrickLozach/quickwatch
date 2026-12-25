# Quickwatch

All your streaming services in one window, for **macOS** and **Windows**.
Based on [Wianu](https://github.com/timwehrle/wianu) by Tim Wehrle (macOS only), rebuilt with
[Tauri 2](https://tauri.app) so the same app runs on both systems.

## What it does

- **Every service in one place**: Canal+, Netflix, Prime Video, Disney+, HBO Max, Apple TV,
  Paramount+, france.tv, ARTE, TF1+, M6+, YouTube, Crunchyroll, plus any site you add.
  You sign in once in each service; Quickwatch keeps the sessions.
- **One search across all of them** (catalogue data from JustWatch), with direct links that open
  the title in the right service, and a switch between "on my services" and "everywhere".
- **Scores the services do not show**: IMDb (with vote count), Rotten Tomatoes (Tomatometer,
  Certified Fresh) and TMDB on every poster; filter by a minimum score and sort by score in
  search, recommendations and community picks.
- **Continue Watching for every service**: Quickwatch follows the video that plays in any service
  and lets you resume it from the home page. Services that resume by themselves (Netflix, Canal+,
  Prime Video, Disney+, HBO Max, Apple TV) are reopened on the right page; the others are put back
  at the right second. The Continue Watching rows of Netflix, Prime Video, Disney+, HBO Max and
  Apple TV are also imported (readers from Wianu).
- **Recommendations for the moment**: what you usually watch at this hour and on this day of the
  week (series on weekday evenings, films on Saturday nights...), similar titles, genres you pick
  at that time, typical length, only what is included in your subscriptions.
- **Community picks**: titles people recommend to each other in recommendation threads on Reddit
  and Lemmy, in your language (French: r/CineSeries, r/CinemaFrancais, r/france, jlai.lu),
  matched to the catalogue and to your services.
- **Projector and AV receiver friendly**:
  - Quickwatch never changes the display signal while a video plays; full screen is always a
    borderless window (never exclusive full screen).
  - Pick the exact display mode (resolution, refresh rate such as 23.976 / 24 / 50 / 59.94 Hz,
    bit depth), apply it at launch, and lock it: a watchdog checks the display every second and
    puts your mode back if Windows, a driver or another app changes it.
  - Windows: keep HDR on or off, start Quickwatch hidden at login so the lock is always active,
    and one click to turn off the Windows settings that switch the signal by themselves
    (Stream HDR video, automatic video processing, Auto HDR, variable refresh rate).
  - Ask services for SDR only (no HDR / Dolby Vision switching) and stereo only (no 5.1 / Atmos
    re-sync on the receiver).
  - A log of every display change with what was playing, and a playback check that shows which
    DRM modules, codecs and HDR state a service page sees.
- **Ad and tracker blocker** (EasyList and Peter Lowe's list, updated weekly), per service.
- **Keeps playing in the background**: videos and ads don't pause when another app is in front.
- **Automatic, signed updates** that never interrupt a video.
- **7 languages**: English, French, German, Spanish, Italian, Portuguese, Dutch.

## Why Tauri

Streaming services need DRM. Each system's own web engine is the one the services support best:
WKWebView on macOS (FairPlay, like Safari) and WebView2 on Windows (PlayReady, like Microsoft Edge,
which Canal+ lists as supported and uses in its own Windows app). Tauri uses exactly these engines.

## Install

Download the latest release from
[GitHub Releases](https://github.com/PierrickLozach/quickwatch/releases/latest):

- **macOS**: `Quickwatch_x.y.z_universal.dmg`. Put the app in the **Applications folder of your
  home folder** (`~/Applications`), not in `/Applications`: the app has no Apple Developer ID, so
  macOS only lets it update itself silently from your own folder (in `/Applications` it asks for
  your password at each update). It is not notarised by Apple: the first time, right-click the
  app > Open (or run `xattr -dr com.apple.quarantine ~/Applications/Quickwatch.app`).
- **Windows**: `Quickwatch_x.y.z_x64-setup.exe` (installs for the current user, no admin rights).
  The installer is not code-signed, so SmartScreen asks once: More info > Run anyway.

After that, updates install themselves.

## Development

```bash
npm ci --include=dev
npm run tauri dev           # run
npx vitest run              # interface tests
(cd src-tauri && cargo test)  # native tests (runs the display backend on this machine)
npm run tauri build         # build
```

Live tests against JustWatch and Lemmy: `QW_LIVE=1 npx vitest run tests/live`.
Debug logs: start the app with `QW_DEBUG=1`.

### Releases

Push a tag `vX.Y.Z`: GitHub Actions runs the tests on macOS and Windows, builds the universal macOS
app and the Windows installer, signs the update packages and publishes `latest.json`, which every
installed copy checks every 6 hours. The signing key is in the repository secrets
`TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.

## Black picture on a Mac with a DisplayLink dock

DisplayLink docks drive their screens by capturing the screen image. While that capture runs,
macOS hides DRM-protected video (Netflix, Canal+, Disney+...) on every screen and in every app:
you hear the sound and see the subtitles over a black picture. Safari and Chrome do the same, and
no app can get around it. Quickwatch shows a banner when this happens and can pause DisplayLink
Manager while you watch. For a permanent fix, connect your screens without DisplayLink (Apple
silicon Pro and Max chips drive several external screens over Thunderbolt or HDMI).

## Privacy

History, settings and sign-ins stay on your computer. There is no account and no analytics.
Quickwatch contacts JustWatch (catalogue), Reddit and Lemmy (public threads) and GitHub (updates).
Service pages cannot call the app: Quickwatch reads their player state itself.

## License

GPL-3.0-or-later, like Wianu. See `LICENSE` and `NOTICE`.
