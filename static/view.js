// Text and order rules of the web app, with no DOM code, so that node can test them.

const pad = (n) => String(n).padStart(2, "0");

/** The local date of a time, as YYYY-MM-DD. */
export const isoDate = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

export function addDays(d, n) {
  const x = new Date(d.getFullYear(), d.getMonth(), d.getDate());
  x.setDate(x.getDate() + n); // not 24 h: a day can have 23 or 25
  return x;
}

export const clock = (ms) => new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

/** An event with only a date must not move to another day in another time zone. */
export function startOf(e) {
  if (!e.tbd) return new Date(e.start);
  const [y, m, d] = e.tbd.split("-").map(Number);
  return new Date(y, m - 1, d);
}

export const shortDay = (d) => d.toLocaleDateString([], { day: "numeric", month: "short" });

/** The two lines at the left of an event: when, and its state. */
export function when(e, withDay = false) {
  const live = e.status === "live" && !(e.sport === "golf" && e.paused);
  let top = e.tbd || e.kind === "tournament" ? shortDay(startOf(e)) : clock(e.start);
  if (withDay && !e.tbd && e.kind !== "tournament") top = shortDay(startOf(e));
  let low = e.clock;
  if (e.status === "scheduled") {
    low = withDay && !e.tbd && e.kind !== "tournament" ? clock(e.start) : e.tbd && e.kind !== "tournament" ? "TBD" : "";
    if (e.kind === "tournament" && e.last_day) low = `– ${shortDay(startOf({ tbd: e.last_day }))}`;
  }
  if (e.status === "live" && !low) low = "Live";
  if (e.status === "finished" && !low) low = "Finished";
  return { top, low, live };
}

/** What stands in place of the two teams, for a race or a tournament. */
export function headline(e) {
  if (e.group && e.group !== e.name) return { main: e.name, sub: e.group };
  return { main: e.name, sub: e.venue };
}

export function leaders(e, n = 3) {
  if (e.status !== "live" && e.status !== "finished") return "";
  if (e.kind === "card") return e.field.slice(0, 1).map((x) => x.name).join("");
  return e.field.slice(0, n).map((x) => `${x.pos} ${x.name} ${x.score}`.trim()).join(" · ");
}

/** Golf gives the tee time of a player as an ISO time. */
export function entryDetail(x) {
  return /^\d{4}-\d\d-\d\dT/.test(x.detail) ? clock(Date.parse(x.detail)) : x.detail;
}

/** Events by league, in the order of the league list, followed leagues first. */
export function byLeague(events, leagues, followed) {
  const rank = new Map(leagues.map((l) => [l.id, l.rank]));
  const groups = new Map();
  for (const e of events) {
    if (!groups.has(e.league)) groups.set(e.league, []);
    groups.get(e.league).push(e);
  }
  return [...groups].sort(([a], [b]) => followed.has(b) - followed.has(a) || (rank.get(a) ?? 999) - (rank.get(b) ?? 999));
}

/**
 * Events by their start only, in blocks of one league. A league can have more than one block, so that
 * an event keeps its place when it starts or ends.
 */
export function byStart(events, leagues) {
  const rank = new Map(leagues.map((l) => [l.id, l.rank]));
  const place = (e) => rank.get(e.league) ?? 999;
  const blocks = [];
  for (const e of [...events].sort((a, b) => a.start - b.start || place(a) - place(b) || a.league.localeCompare(b.league) || a.id.localeCompare(b.id))) {
    if (blocks.at(-1)?.[0] !== e.league) blocks.push([e.league, []]);
    blocks.at(-1)[1].push(e);
  }
  return blocks;
}

/** True if `side` did not win: it lost, or the result is a draw. Its name and score are then gray. */
export const isGray = (e, side, other) =>
  e.status === "finished" && (other.winner || (!side.winner && side.score !== "" && side.score === other.score));

export const isFollowed = (e, ids) =>
  ids.has(e.league) || [e.home, e.away].some((s) => s && ids.has(s.id)) || e.field.some((x) => ids.has(x.id));

/** True if the phone gives notifications for this event: its own bell, or else those of its teams and league. */
export function notifies(e, follows, settings) {
  const own = follows.find((f) => f.kind === "event" && f.id === e.id);
  return own ? own.notify : usualBell(e, follows, settings);
}

const usualBell = (e, follows, settings) =>
  settings[e.kind] !== false && isFollowed(e, new Set(follows.filter((f) => f.kind !== "event" && f.notify).map((f) => f.id)));

/** The request that changes the bell of one event. The usual state needs no entry. */
export function bellChange(e, follows, settings) {
  const notify = !notifies(e, follows, settings);
  return { kind: "event", id: e.id, notify, on: notify !== usualBell(e, follows, settings) };
}

/** The number in "54.3" or "12/30", for the bars of the statistics. */
export function shares(home, away) {
  const [h, a] = [home, away].map((x) => Math.max(0, parseFloat(x) || 0));
  if (h + a <= 0) return [0, 0];
  return [Math.round((10 * h) / (h + a)), Math.round((10 * a) / (h + a))];
}

/** `foulsCommitted` -> `Fouls committed` */
export function label(name) {
  if (name.includes(" ")) return name;
  const s = name.replace(/([a-z])([A-Z])/g, "$1 $2").toLowerCase();
  return s.charAt(0).toUpperCase() + s.slice(1);
}

export const SETTINGS = [
  ["reminder", "Before the start", "A reminder before each game, race or round"],
  ["start", "Start", "Game, race or golf round started"],
  ["score", "Goals and points", "Not for basketball: there are too many"],
  ["period", "Half-time and periods", "End of a half, quarter, set or golf round"],
  ["red_card", "Red cards", "Soccer"],
  ["leader", "New leader", "Golf tournaments and races"],
  ["end", "Final result", "Game, race or tournament finished"],
  ["change", "Time changes", "New start time, postponed or cancelled"],
  ["qualifying", "Qualifying", "Also send the notifications above for qualifying"],
  ["practice", "Practice", "Also send the notifications above for practice"],
];

/** "Premier League · 2026-27 English Premier League" says it two times. */
export const tableName = (league, table) => (!table || table.includes(league) ? table || league : `${league} · ${table}`);

/** The views of the tables, the one to show, and its tables. A table without a view is always there. */
export function tablesOf(tables, wanted) {
  const views = [...new Set(tables.map((t) => t.view).filter(Boolean))];
  const shown = views.includes(wanted) ? wanted : views[0];
  return { views, shown, list: tables.filter((t) => !t.view || t.view === shown) };
}
