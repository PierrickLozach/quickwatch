# Changelog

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
