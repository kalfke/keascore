# KeaScore

A private score tracker in the style of SofaScore, with golf and many race series.

* **One server binary** (Rust, axum, SQLite). It reads the calendars and scores from public sources and
  serves a web app and a JSON API.
* **Android app** in `android/` (Kotlin, Jetpack Compose). It keeps a copy of the followed events, so
  reminders also work when the phone cannot reach the server.
* **Notifications**, each type with its own switch: before the start, start, goals, half-time and periods,
  red cards, new leader, final result, time changes. Qualifying and practice have their own switches.

There is no sign-in: all clients share one list of favorites. Run it only on a private network or a VPN.

## Sources

| Source | Used for | Documented for programs |
|---|---|---|
| site.api.espn.com | soccer, golf, F1, IndyCar, NASCAR, US sports, tennis, UFC | no |
| api.motogp.pulselive.com | MotoGP, Moto2, Moto3, live timing | no |
| [TheSportsDB](https://www.thesportsdb.com/documentation) | WEC, IMSA, WRC, Formula E, DTM, WorldSBK, BTCC, Dakar, Bulgarian league, USL League Two; second source for the others | yes |
| [sportstimes/f1](https://github.com/sportstimes/f1) | F2, F3, F1 Academy; second source for F1, IndyCar, MotoGP | open data |

### Backups

When ESPN does not answer, the server asks other sources (`src/sources/backup.rs`). ESPN always wins when it is back.

| Source | Scores | Tables | Statistics |
|---|---|---|---|
| [SportScore](https://sportscore.com/developers/) (wants a visible link) | soccer, NBA, WNBA | large soccer leagues, NBA, WNBA | the same |
| api-web.nhle.com | NHL | NHL | NHL |
| statsapi.mlb.com | MLB | MLB | MLB |
| [OpenLigaDB](https://www.openligadb.de) | Bundesliga | Bundesliga | Bundesliga |
| [Jolpica](https://github.com/jolpica/jolpica-f1) | | Formula 1 | |
| TheSportsDB | some final results: the free key gives 3 games a day | | |

A match of a backup is used only if both teams and the start time fit, and no other match fits as well. A score that
goes down after a change of the source must come two times. A table is used only if most of its teams are known.

The leagues are in `src/catalog.rs`. TheSportsDB and sportstimes/f1 have no live scores in the free version:
for those, the clock decides if an event runs, and results come later or not at all.

### How the server stays polite

All requests go through `src/fetch.rs`:

* one request at a time for each host, with a pause between requests (2 s for ESPN, 7.5 s for TheSportsDB);
* a limit for each host and day, which a restart does not reset;
* after a 429 or 403, no request for 15 minutes, then 30, up to 1 day; `Retry-After` is obeyed;
* a refusal of one address of ESPN's API also stops the requests to the other one;
* a redirect or a page that is not JSON counts as an error, because it can be a hidden block;
* calendars are read 1 or 2 times a day;
* scores are read each 60 s, and only while a *followed* event runs or somebody looks at the page of today.
  All soccer matches of a day are one request. Golf is read each 5 minutes;
* a page that opens asks for new scores first, if the last ones are older than 20 s (a match), 45 s (a team or
  a competition), 90 s (a day) or some minutes (golf and practice). It waits 4 s at most, and then it shows what the server has;
* match details and tables are read when somebody opens them, and then kept. After an error, the next try is 5 minutes
  later. When 2 clients open the same page, there is one request;
* each logo is read once. A missing one is asked for again after a week.

The page **Settings → Sources** shows the requests of today, the requests, errors and
refusals (429 and 403) of each day of the last month, and all differences between two sources.

## Configuration

| Variable | Default | |
|---|---|---|
| `KEASCORE_BIND` | `0.0.0.0:8080` | listen address |
| `KEASCORE_DATA_DIR` | `./data` (`/data` in Docker) | database and logos |
| `KEASCORE_LIVE_SECS` | `60` | time between two reads of live scores (30–3600) |
| `KEASCORE_SPORTSDB_KEY` | `123` | key of TheSportsDB; `123` is the free public key |
| `KEASCORE_FETCH` | `true` | `false`: no requests to the sources |
| `KEASCORE_APK_DIR` | `$DATA_DIR/apk` | `keascore.apk` and `keascore.json`, for the download |

`follows.default.json` has the favorites of a new installation.

## Develop and test

```sh
cargo run                         # http://localhost:8080
cargo test                        # server; sends no requests
cargo llvm-cov                    # the same with coverage
node --test tests/ui/              # web app
(cd android && ./gradlew :core:test -Pkeascore.coreOnly=true)   # Android rules, on any JVM
```

`KEASCORE_TEST_URL=http://127.0.0.1:8080` also runs the Android client against a server; it changes nothing there.

### Checks before each commit

```sh
git config core.hooksPath .githooks   # once for each clone
```

Then `git commit` runs `rustfmt` and `clippy` if Rust files changed, and `ktlint` on the Kotlin files of the commit.
A problem stops the commit. To correct the style: `cargo fmt`, and `ktlint -F <files>`.

`ktlint` is one file from its [releases](https://github.com/pinterest/ktlint/releases) (2.0.0 is in use); put it in
the `PATH`. Its settings are in `.editorconfig`.

### Build the APK

```sh
cd android
./gradlew :app:assembleDebug      # on ARM64 Linux: muvm -- bash -c "cd $PWD && ./gradlew --no-daemon :app:assembleDebug"
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

### Favorites and bells

The star puts a team, player or competition in the favorites. The bell next to it turns the notifications on or
off, so that a favorite can be silent. One bell is enough: a match gives notifications if one of its teams or its
competition has the bell on. In the matches of the favorites, each match also has its own bell, which decides for
that match only and also shows its setting after the end. These matches follow their start time.

### Pages of competitions and teams

* **Standings**: a colour shows the places for a cup, the playoffs or the relegation. ESPN sends the zones for soccer;
  for the NFL, NBA, NHL and MLB, they come from the rules of the playoffs.
  The NFL, NBA, WNBA, NHL, MLB and MLS have a button for the conferences, the divisions (if there are some) and all teams.
* **Playoffs**: NFL, NBA, WNBA, MLB, NHL, MLS, college football and men's college basketball. From one month before the
  start, the page shows the new ones, and until then the last ones.
* **A match** has the standings with its two teams, if its competition has a table.
* The teams of a page have a yellow row in a table, and the favorites have a blue one.
* **A team** has its matches, results, competitions, the tables of its leagues (of a cup, only its group), and its statistics. ESPN has no
  statistics for soccer teams, so these come from the table and the players.

### Updates of the app

When the app comes to the front (at most once an hour), it asks its server for the newest version. If there
is one, a dialog offers to download and install it. "Later" hides that version; **Settings → This phone** still
offers it. The app checks the SHA-256 of the download, and Android asks before each install. A debug build
does not check by itself, because it has another key.

For the first install, open the web app on the phone and use the download button at the top. The button shows
only if the server has a published app.

To publish a version, commit, and then:

```sh
cd android && ./gradlew :app:publishApk
```

This makes `app/build/publish/keascore.apk` (the signed release APK) and `keascore.json` (version, commit, size
and SHA-256). Put both in `KEASCORE_APK_DIR`, the APK first. The server needs no restart.

* The version number is the number of commits that changed `android/` (without its tests). Do not rewrite
  these commits: Android refuses an update with a lower number.
* The key is in `~/.config/keascore/release-signing.properties` (`storeFile`, `storePassword`, `keyAlias`,
  `keyPassword`). Keep a copy: an update must have the key of the installed app.

To use a development server on a phone: `adb reverse tcp:8080 tcp:8080`, then connect to `http://localhost:8080`.

## How notifications work

1. The server compares each new state of an event with the old one (`src/diff.rs`) and stores what happened.
2. The app syncs each 15 minutes and sets one exact alarm for the next reminder or start (`Planner.kt`).
3. When a followed game starts, the app opens a connection that waits on the server for news
   (`LiveService.kt`). It closes after the game. Android demands a notification for this: the silent "Live
   connection". It shows the score only if "Goals and points" is on. Only you can hide it:
   the settings of the app have a button that opens its Android page. The goals still come at once. Golf uses only
   the 15-minute sync, because a tournament runs for days.
