import {
  SETTINGS, addDays, bellChange, byLeague, byStart, clock, entryDetail, headline, isFollowed, isGray, isoDate, label, leaders, notifies, shares, shortDay, startOf, tableName, tablesOf, when,
} from "./view.js";

const PATHS = {
  star: "M12 17.3 18.2 21l-1.6-7L22 9.2l-7.2-.6L12 2 9.2 8.6 2 9.2 7.5 14l-1.7 7z",
  bell: "M12 22a2 2 0 0 0 2-2h-4a2 2 0 0 0 2 2m6-6v-5c0-3.1-1.6-5.6-4.5-6.3V4a1.5 1.5 0 0 0-3 0v.7C7.6 5.4 6 7.9 6 11v5l-2 2v1h16v-1z",
  cog: "M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58c.18-.14.23-.41.12-.61l-1.92-3.32c-.12-.22-.37-.29-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54c-.04-.24-.24-.41-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58c-.18.14-.23.41-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6",
  belloff: "M20 18.7 7.8 6.1 5.3 3.5 4 4.8l2.8 2.8A7.700 7.700 0 0 0 6 11v5l-2 2v1h13.7l2 2 1.300-1.300zM12 22a2 2 0 0 0 2-2h-4a2 2 0 0 0 2 2m6-7.300V11c0-3.100-1.600-5.600-4.500-6.300V4a1.500 1.500 0 0 0-3 0v.7l-1 .3z",
  list: "M3 5h18v3H3zm0 5.500h18v3H3zM3 16h18v3H3z",
  cup: "M19 5h-2V3H7v2H5a2 2 0 0 0-2 2v1a5 5 0 0 0 4.400 4.900A5 5 0 0 0 11 15.900V19H7v2h10v-2h-4v-3.100a5 5 0 0 0 3.600-3A5 5 0 0 0 21 8V7a2 2 0 0 0-2-2M5 8V7h2v3.800A3 3 0 0 1 5 8m14 0a3 3 0 0 1-2 2.800V7h2z",
  left: "m15.400 7.400-1.400-1.400-6 6 6 6 1.400-1.400L10.800 12z",
  right: "m8.600 16.600 1.400 1.400 6-6-6-6-1.400 1.400 4.600 4.600z",
  plus: "M19 13h-6v6h-2v-6H5v-2h6V5h2v6h6z",
  soccer: "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20m0 5 3.800 2.800-1.500 4.400H9.700L8.200 9.800zm-7.900 5.600 2-1.300 1.300 4-1.500 1.600a8 8 0 0 1-1.800-4.300m5.300 6.900.800-2.400h3.600l.8 2.400a8 8 0 0 1-5.200 0m8.500-1.600-1.500-1.600 1.300-4 2.200 1.300a8 8 0 0 1-2 4.300M18 6.700l-.7 2.500L13.200 6V4.100A8 8 0 0 1 18 6.700M10.800 4.100V6L6.700 9.200 6 6.700a8 8 0 0 1 4.800-2.600",
  golf: "M8 2v15.200c-2.300.3-4 1.200-4 2.300C4 20.900 7.100 22 11 22s7-1.100 7-2.500c0-1.200-2.200-2.200-5-2.400V22h-3V11l9-4.500z",
  motorsport: "M4 13a8 8 0 0 1 8-8h4l4 5v7a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2zm6-2-1 4h9v-4z",
  football: "M20.500 3.500C17 2 10.600 2.500 6.500 6.500s-4.500 10.500-3 14c3.500 1.500 9.900 1 14-3s4.500-10.500 3-14M8.300 17.100l-1.400-1.400 1.400-1.400-1-1 1.400-1.400 1 1 1.500-1.500-1-1 1.400-1.400 1 1 1.700-1.700 1.400 1.400-1.700 1.700 1 1-1.400 1.400-1-1-1.500 1.500 1 1-1.400 1.400-1-1z",
  basketball: "M11 2.100A10 10 0 0 0 5.700 4.300 10 10 0 0 1 8.900 11H11zm2 0V11h2.100a10 10 0 0 1 3.200-6.700A10 10 0 0 0 13 2.100M4.300 5.700A10 10 0 0 0 2.100 11h4.800a8 8 0 0 0-2.600-5.300m15.400 0a8 8 0 0 0-2.600 5.300h4.800a10 10 0 0 0-2.200-5.300M2.100 13a10 10 0 0 0 2.200 5.300A8 8 0 0 0 6.900 13zm6.800 0a10 10 0 0 1-3.200 6.700 10 10 0 0 0 5.300 2.200V13zm4.100 0v8.900a10 10 0 0 0 5.300-2.200 10 10 0 0 1-3.200-6.700zm4.100 0a8 8 0 0 0 2.600 5.300 10 10 0 0 0 2.200-5.300z",
  baseball: "M20.600 2.800a1.900 1.900 0 0 0-2.700.1L8.200 13.500 4.500 18l-.8-.2-1.700 1.700L4.500 22l1.700-1.700-.2-.8 4.500-3.700L21.100 6.100a2.300 2.300 0 0 0-.5-3.300M6 3a3.500 3.500 0 1 0 0 7 3.500 3.500 0 0 0 0-7",
  hockey: "M4 3l6.500 12H3v4h8.500a3 3 0 0 0 2.600-1.500L21 4l-2.600-1.300-6.200 10.800L6.600 1.700zM16 17h6v3h-6z",
  tennis: "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20M4 12c0-2 .8-3.900 2-5.300a7 7 0 0 1 0 10.600A8 8 0 0 1 4 12m8 8a8 8 0 0 1-4.500-1.400 9 9 0 0 0 0-13.200 8 8 0 0 1 9 0 9 9 0 0 0 0 13.200A8 8 0 0 1 12 20m6-2.700a7 7 0 0 1 0-10.600 8 8 0 0 1 0 10.600",
  mma: "M7 4h8a4 4 0 0 1 4 4v5a5 5 0 0 1-2 4v3H7v-4a4 4 0 0 1-2-3.500V9h7v2H7v1h7V7H5V6a2 2 0 0 1 2-2",
  rugby: "M20.500 3.500C17 2 10.600 2.500 6.500 6.500s-4.500 10.500-3 14c3.500 1.500 9.900 1 14-3s4.500-10.500 3-14m-5.600 11.400c-2.600 2.600-6.300 3.600-9 3.300-.2-2.700.700-6.500 3.300-9.100s6.300-3.500 9-3.300c.2 2.700-.700 6.500-3.300 9.100",
  download: "M10.500 3h3v9h4L12 18l-5.500-6h4zM4 19h16v2.500H4z",
  aussie: "M12 2C7 2 3 6.500 3 12s4 10 9 10 9-4.500 9-10S17 2 12 2m1 14h-2v-2H9v-2h2v-1H9V9h2V7h2v2h2v2h-2v1h2v2h-2z",
};

const $ = (id) => document.getElementById(id);
const main = $("main");
const dark = matchMedia("(prefers-color-scheme: dark)");

/** Makes an element. All text goes in as text, never as HTML. */
function h(tag, props = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (v == null || v === false) continue;
    if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
    else if (k in e && typeof v !== "string") e[k] = v;
    else e.setAttribute(k === "className" ? "class" : k, v === true ? "" : v);
  }
  e.append(...children.flat(Infinity).filter((c) => c != null && c !== false && c !== ""));
  return e;
}

function icon(name) {
  const s = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  s.setAttribute("viewBox", "0 0 24 24");
  s.setAttribute("class", "i");
  s.setAttribute("aria-hidden", "true");
  const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
  p.setAttribute("d", PATHS[name] ?? PATHS.cup);
  p.setAttribute("fill-rule", "evenodd");
  s.append(p);
  return s;
}

/** `other`: what to show without a picture; usually the first letter. */
function logo(url, name, size, other) {
  const none = () => h("span", { className: "ph", width: size }, (name || "?").charAt(0));
  const place = other ?? none();
  if (!other) {
    place.style.width = place.style.height = `${size}px`;
    place.style.fontSize = `${size / 2.2}px`;
  }
  if (!url) return place;
  const img = h("img", { className: "logo", src: `/logo?u=${encodeURIComponent(url)}${dark.matches ? "&dark=1" : ""}`, alt: "", width: size, height: size, loading: "lazy" });
  img.onerror = () => img.replaceWith(place);
  return img;
}

const leagueLogo = (l, size, other) => logo(l.logo, l.name, size, other);

async function api(path, body) {
  const options = body && { method: "PUT", headers: { "content-type": "application/json" }, body: JSON.stringify(body) };
  const res = await fetch(`/api/v1/${path}`, options);
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `The server answered ${res.status}`);
  return data;
}

// ----- State -----

const state = { sports: [], leagues: [], follows: [], settings: {}, day: null, sport: "all", filter: "all", live: {} };
const ids = () => new Set(state.follows.map((f) => f.id));
const league = (id) => state.leagues.find((l) => l.id === id) ?? { id, name: id, sport: "", country: "" };
const setMe = (me) => ((state.follows = me.follows), (state.settings = me.settings));
const link = (kind, id) => `#/${kind}/${encodeURIComponent(id)}`;

function star(kind, id, name) {
  const on = ids().has(id);
  return h("button", {
    className: "star", type: "button", "aria-pressed": String(on), "aria-label": `${on ? "Unfollow" : "Follow"} ${name}`,
    onclick: async (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      await run(async () => (setMe(await api("follow", { on: !on, kind, id, name })), show()));
    },
  }, icon("star"));
}

function bell(name, on, change) {
  return h("button", {
    className: "star", type: "button", "aria-pressed": String(on), "aria-label": `Notifications for ${name}`, title: `Notifications: ${on ? "on" : "off"}`,
    onclick: async (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      await run(async () => (setMe(await api("follow", change())), show()));
    },
  }, icon(on ? "bell" : "belloff"));
}

const followBell = (f) => bell(f.name, f.notify, () => ({ ...f, on: true, notify: !f.notify }));

/** The star, and for a favorite also the bell: a favorite without the bell gives no notifications. */
function marks(kind, id, name) {
  const f = state.follows.find((x) => x.id === id);
  return h("span", { className: "marks" }, f && followBell({ ...f, name }), star(kind, id, name));
}

/** Runs an action, and shows its error on the page. */
async function run(action) {
  try {
    await action();
  } catch (e) {
    showError(e);
  }
}

function showError(e) {
  $("error")?.remove();
  main.prepend(h("div", { id: "error", role: "alert" }, e instanceof TypeError ? "The KeaScore server does not answer." : e.message));
}

// ----- Parts -----

/** The backup sources of what the page shows now. SportScore allows its use only with a visible link. */
const credits = new Set();
const CREDITS = {
  SportScore: ["Powered by SportScore", "https://sportscore.com/"],
  NHL: ["Data: NHL", "https://www.nhl.com/"],
  MLB: ["Data: MLB", "https://www.mlb.com/"],
  Jolpica: ["Data: Jolpica F1 (CC BY-NC-SA 4.0)", "https://github.com/jolpica/jolpica-f1"],
  OpenLigaDB: ["Data: OpenLigaDB", "https://www.openligadb.de/"],
  TheSportsDB: ["Data: TheSportsDB", "https://www.thesportsdb.com/"],
};
const credit = () => {
  const shown = [...credits].filter((s) => CREDITS[s]);
  return shown.length > 0 && h("p", { className: "credit" }, shown.map((s) => h("a", { href: CREDITS[s][1], target: "_blank", rel: "noopener" }, CREDITS[s][0])));
};

/** `withBell`: in the favorites. The bell also shows its setting after the end. */
function eventRow(e, withDay, withBell) {
  credits.add(e.source);
  const w = when(e, withDay);
  const time = h("div", { className: "when" }, h("div", {}, w.top), h("div", { className: w.live ? "live" : "" }, w.low));
  let body;
  if (e.home && e.away) {
    const side = (s, o) =>
      h("div", { className: `side${isGray(e, s, o) ? " lost" : ""}` },
        logo(s.logo, s.name, 20), h("span", {}, s.name),
        e.sport === "tennis" && s.periods.map((p) => h("i", { className: "p" }, p)),
        h("b", { className: w.live ? "live" : "" }, s.score));
    body = [side(e.home, e.away), side(e.away, e.home)];
  } else {
    const t = headline(e);
    const top = leaders(e);
    body = [h("div", { className: "side" }, h("span", {}, t.main)), t.sub && h("div", { className: "lead" }, t.sub), top && h("div", { className: "lead" }, top)];
  }
  // An old playoff game has no page.
  return h(e.id ? "a" : "div", { className: "row", href: e.id && link("event", e.id) }, time, h("div", { className: "grow" }, body),
    withBell && bell(e.home && e.away ? `${e.home.name} - ${e.away.name}` : e.name, notifies(e, state.follows, state.settings), () => bellChange(e, state.follows, state.settings)));
}

/** `plain`: without the star and bell, for the favorites. */
function leagueHead(id, plain) {
  const l = league(id);
  return h("div", { className: "league" },
    leagueLogo(l, 28, h("span", { className: "badge" }, icon(l.sport))),
    h("a", { href: link("league", id) }, l.country && h("small", {}, l.country), h("b", {}, l.name)),
    !plain && marks("league", id, l.name));
}

const groups = (events, withDay) =>
  byLeague(events, state.leagues, ids()).map(([id, list]) => h("section", { className: "card" }, leagueHead(id), list.map((e) => eventRow(e, withDay))));

/** The matches of one day in the favorites. */
const favorites = (events, withDay) =>
  byStart(events, state.leagues).map(([id, list]) => h("section", { className: "card" }, leagueHead(id, true), list.map((e) => eventRow(e, withDay, true))));

function tabs(list) {
  $("tabs").replaceChildren(...list.map((t) =>
    h(t.href ? "a" : "button", { href: t.href, onclick: t.go, "aria-current": t.on && "true" },
      h("span", { className: "with" }, t.name, t.n > 0 && h("span", { className: "n", title: `${t.n} live` }, String(t.n))))));
  $("tabs").querySelector("[aria-current]")?.scrollIntoView({ block: "nearest", inline: "center" });
}

const chips = (list) =>
  h("div", { className: "chips" }, list.map((c) => h("button", { className: "chip", type: "button", "aria-pressed": String(!!c.on), onclick: c.go }, c.icon && icon(c.icon), c.name)));

const empty = (text) => h("p", { className: "card empty" }, text);

// ----- Pages: each returns the content of <main> -----

async function matchesPage() {
  const day = state.day ?? new Date(); // null: today, also after midnight
  const from = addDays(day, 0);
  const query = new URLSearchParams({ from: +from, to: +addDays(from, 1), date: isoDate(from) });
  const data = await api(`day?${query}`);
  state.live = data.live;
  const go = (sport) => () => ((state.sport = sport), show());
  tabs([
    { name: "All", on: state.sport === "all", go: go("all") },
    ...state.sports.map((s) => ({ name: s.name, n: data.live[s.id], on: state.sport === s.id, go: go(s.id) })),
  ]);

  const mine = ids();
  const today = isoDate(new Date());
  const setDay = (d) => () => ((state.day = isoDate(d) === today ? null : d), show());
  const strip = [-3, -2, -1, 0, 1, 2, 3].map((n) => {
    const d = addDays(day, n);
    const name = isoDate(d) === today ? "Today" : d.toLocaleDateString([], { weekday: "short" });
    return h("button", { type: "button", onclick: setDay(d), "aria-current": n === 0 && "date", "aria-label": d.toDateString() }, name, h("b", {}, String(d.getDate())));
  });
  const filter = (f) => () => ((state.filter = f), show());
  let events = data.events.filter((e) => state.sport === "all" || e.sport === state.sport);
  if (state.filter === "live") events = events.filter((e) => e.status === "live");
  if (state.filter === "mine") events = events.filter((e) => isFollowed(e, mine));
  return [
    h("div", { className: "card days" },
      h("button", { className: "step", type: "button", "aria-label": "One week back", onclick: setDay(addDays(day, -7)) }, icon("left")),
      h("div", { className: "strip" }, strip),
      h("button", { className: "step", type: "button", "aria-label": "One week on", onclick: setDay(addDays(day, 7)) }, icon("right"))),
    chips([
      { name: "All", on: state.filter === "all", go: filter("all") },
      { name: "Live", on: state.filter === "live", go: filter("live") },
      { name: "Favorites", icon: "star", on: state.filter === "mine", go: filter("mine") },
      isoDate(day) !== today && { name: "Today", go: setDay(new Date()) },
    ].filter(Boolean)),
    ...(events.length ? groups(events) : [empty(state.filter === "live" ? "No live events now." : "No events on this day.")]),
  ];
}

const fav = { tab: "matches", sport: "all" };

async function favoritesPage() {
  const go = (tab) => () => ((fav.tab = tab), show());
  tabs(["matches", "teams", "leagues"].map((t) => ({ name: { matches: "Matches", teams: "Teams", leagues: "Competitions" }[t], on: fav.tab === t, go: go(t) })));
  if (fav.tab === "matches") {
    const { events } = await api("sync");
    // What runs or ended today is with the matches of today. The next day, the results go down, for one day.
    const today = new Date();
    const endedOn = (day) => events.filter((e) => e.status === "finished" && (e.last_day ?? isoDate(startOf(e))) === isoDate(day));
    const past = endedOn(addDays(today, -1));
    const next = events.filter((e) => e.status === "scheduled" && isoDate(startOf(e)) >= isoDate(today)).sort((a, b) => a.start - b.start).slice(0, 80);
    const days = new Map();
    const add = (day, e) => days.set(isoDate(day), [...(days.get(isoDate(day)) ?? []), e]);
    for (const e of [...events.filter((x) => x.status === "live"), ...endedOn(today)]) add(today, e);
    for (const e of next) add(startOf(e), e);
    const name = (day) => startOf({ tbd: day }).toLocaleDateString([], { weekday: "long", day: "numeric", month: "long" });
    return [
      [...days].sort(([a], [b]) => a.localeCompare(b)).map(([day, list]) => [h("h2", {}, name(day)), ...favorites(list)]),
      past.length > 0 && [h("h2", {}, "Results"), ...favorites(past, true)],
      !(days.size + past.length) && empty("No matches now. The server can still be loading its calendars."),
    ];
  }
  const kind = fav.tab === "teams" ? "team" : "league";
  const all = state.follows.filter((f) => f.kind === kind).sort((a, b) => a.name.localeCompare(b.name));
  const used = state.sports.filter((s) => all.some((f) => f.sport === s.id));
  const pick = (s) => () => ((fav.sport = s), show());
  if (!used.some((s) => s.id === fav.sport)) fav.sport = "all";
  return [
    chips([{ name: "All sports", on: fav.sport === "all", go: pick("all") }, ...used.map((s) => ({ name: s.name, icon: s.id, on: fav.sport === s.id, go: pick(s.id) }))]),
    h("div", { className: "grid" },
      all.filter((f) => fav.sport === "all" || f.sport === fav.sport).map((f) =>
        h("a", { className: "tile", href: link(kind, f.id) }, icon(f.sport), kind === "team" ? logo(f.logo, f.name, 48) : leagueLogo(league(f.id), 48, h("span", { className: "ph pad" }, icon(f.sport))), h("span", {}, f.name), h("span", { className: "marks" }, followBell(f)))),
      h("a", { className: "tile add", href: kind === "team" ? "#/search" : "#/leagues" }, h("span", {}, icon("plus")), "Add")),
  ];
}

function leaguesPage() {
  tabs([{ name: "All competitions", on: true }]);
  return state.sports.map((s) => {
    const list = state.leagues.filter((l) => l.sport === s.id);
    return [h("h2", {}, s.name), h("section", { className: "card" }, list.map((l) => leagueHead(l.id)))];
  });
}

const more = { id: "", key: "", details: null };

const fixture = { id: "", tab: "match" };

async function eventPage(id) {
  if (fixture.id !== id) Object.assign(fixture, { id, tab: "match" });
  const { event: e, weekend } = await api(`event?id=${encodeURIComponent(id)}`);
  // The details can take some seconds: show the page now, and again when they come.
  const key = `${id} ${e.status} ${e.seq}`;
  if (more.key !== key) {
    Object.assign(more, { key, details: more.id === id ? more.details : null, id });
    api(`details?id=${encodeURIComponent(id)}`).then((d) => {
      if (more.key !== key) return;
      more.details = d.details;
      if (d.details && location.hash === link("event", id)) show();
    }, () => {});
  }
  const details = more.details;
  const l = league(e.league);
  const teams = [e.home?.id, e.away?.id].filter(Boolean);
  const hasTable = l.standings && teams.length > 0;
  const go = (tab) => () => ((fixture.tab = tab), show());
  tabs([hasTable && { name: "Match", on: fixture.tab === "match", go: go("match") }, hasTable && { name: "Standings", on: fixture.tab === "standings", go: go("standings") },
    { name: l.name, href: link("league", l.id), on: !hasTable }].filter(Boolean));
  credits.add(e.source);
  const w = when(e);
  const mine = ids();
  const date = startOf(e).toLocaleDateString([], { weekday: "long", day: "numeric", month: "long", year: "numeric" });
  const out = [];
  const state2 = h("div", { className: w.live ? "live" : "dim" }, e.status === "scheduled" ? (e.tbd ? "Time not known" : clock(e.start)) : w.low);
  if (e.home && e.away) {
    const side = (s) => h(s.id ? "a" : "div", { href: s.id && link("team", s.id) }, logo(s.logo, s.name, 64), h("span", {}, s.name), s.record && h("small", { className: "dim" }, s.record));
    out.push(h("section", { className: "card score" }, side(e.home),
      h("div", {}, h("div", { className: `big${w.live ? " live" : ""}` }, e.home.score ? `${e.home.score} - ${e.away.score}` : "–"), state2), side(e.away)));
    const n = Math.max(e.home.periods.length, e.away.periods.length);
    if (n > 0 && e.sport !== "soccer") {
      out.push(h("section", { className: "card scroll" }, h("table", {},
        h("tr", {}, h("th"), h("th"), [...Array(n).keys()].map((i) => h("th", {}, String(i + 1))), h("th", {}, "T")),
        [e.home, e.away].map((s) => h("tr", {}, h("td", {}, logo(s.logo, s.name, 20)), h("td", {}, s.short || s.name), [...Array(n).keys()].map((i) => h("td", {}, s.periods[i] ?? "")), h("td", {}, h("b", {}, s.score)))))));
    }
  } else {
    const t = headline(e);
    out.push(h("section", { className: "card pad" }, h("h1", {}, t.main), t.sub && h("div", { className: "dim" }, t.sub), state2));
  }
  if (hasTable && fixture.tab === "standings") {
    const d = later(`event/tables?id=${encodeURIComponent(id)}`, () => fixture.id === id && fixture.tab === "standings");
    if (!d) return [...out, empty("Loading…")];
    credits.add(d.source);
    return [...out, d.tables.length ? leagueTables(d.tables.map((t) => ({ ...t, name: tableName(l.name, t.name) })), teams) : empty("No standings now.")];
  }
  if (weekend.length > 1) {
    out.push(h("h2", {}, "Weekend"), h("section", { className: "card" }, weekend.map((x) => eventRow({ ...x, group: "", venue: "" }, true))));
  }
  const plays = details?.plays?.length ? details.plays : e.incidents.map((i) => ({ clock: i.clock, kind: i.kind, home: i.home, text: i.kind === "cancelled_goal" ? `Goal cancelled: ${i.player}` : i.player, score: "" }));
  if (plays.length) {
    const sign = { goal: "⚽", cancelled_goal: "⚽ ✕", own_goal: "⚽ OG", penalty: "⚽ P", missed_penalty: "✕ P", yellow: "🟨", red: "🟥", sub: "⇄", score: "•" };
    out.push(h("h2", {}, "Timeline"), h("section", { className: "card" }, plays.map((p) =>
      h("div", { className: `inc${p.home ? "" : " away"}` }, h("span", { className: "c" }, p.clock), h("span", {}, sign[p.kind] ?? "•"), h("span", { className: "grow" }, p.text), p.score && h("b", {}, p.score)))));
  }
  if (e.field.length && e.kind === "card") {
    out.push(h("h2", {}, "Fights"), h("section", { className: "card" }, e.field.map((x) => h("div", { className: "set" }, h("div", { className: "grow" }, x.name, h("small", {}, x.detail)), x.score && h("b", {}, x.score)))));
  } else if (e.field.length) {
    const golf = e.sport === "golf";
    out.push(h("h2", {}, e.status === "scheduled" ? "Players" : golf ? "Leaderboard" : "Result"), h("section", { className: "card scroll" }, h("table", {},
      h("tr", {}, h("th", {}, "#"), h("th", {}, golf ? "Player" : "Driver"), e.field.some((x) => x.score) && h("th", {}, golf ? "Total" : "Time"), e.field.some((x) => x.detail) && h("th", {}, golf ? "Thru" : "Gap")),
      e.field.map((x) => h("tr", { className: mine.has(x.id) ? "me" : "" }, h("td", {}, x.pos), h("td", {}, h("span", { className: "who" }, x.flag && logo(x.flag, x.name, 18), h("span", { className: "grow" }, x.name), star("team", x.id, x.name))),
        e.field.some((y) => y.score) && h("td", { className: golf && x.score.startsWith("-") ? "under" : "" }, h("b", {}, x.score)), e.field.some((y) => y.detail) && h("td", {}, entryDetail(x)))))));
  }
  if (details?.stats?.length) {
    out.push(h("h2", {}, "Statistics"), h("section", { className: "card" }, details.stats.map((s) => {
      const [a, b] = shares(s.home, s.away);
      return h("div", { className: "stat" }, h("div", {}, h("b", {}, s.home), h("span", { className: "dim small" }, label(s.name)), h("b", {}, s.away)), h("div", { className: "meter" }, h("i", { className: `w${a}` }), h("i", { className: `w${b}` })));
    })));
  }
  if (details?.lineups?.length) {
    const player = (p) => h("div", { className: "pl" }, h("b", {}, p.number), h("span", { className: "grow" }, p.name, p.changed && " ⇄"), h("span", { className: "dim" }, p.position));
    out.push(h("h2", {}, "Lineups"), h("div", { className: "two" }, details.lineups.map((u) => h("section", { className: "card" },
      h("div", { className: "pad" }, h("b", {}, u.home ? e.home?.name : e.away?.name), h("div", { className: "dim small" }, u.formation)), u.starters.map(player),
      u.bench.length > 0 && h("h3", { className: "pad" }, "Substitutes"), u.bench.map(player)))));
  }
  const facts = [["Date", e.tbd ? date : `${date}, ${clock(e.start)}`], ["Competition", l.name], ["Round", e.round], ["Place", e.venue], ["TV", e.tv],
    ["Next start", e.session_start && e.session_start > Date.now() && `${shortDay(new Date(e.session_start))}, ${clock(e.session_start)}`], ["Attendance", details?.attendance !== "0" && details?.attendance], ["Source", l.source]];
  out.push(h("h2", {}, "Information"), h("section", { className: "card" }, facts.filter(([, v]) => v).map(([k, v]) => h("div", { className: "set" }, h("span", { className: "dim" }, k), h("span", { className: "grow", dir: "auto" }, v)))));
  return out;
}

const isOpen = (e) => ["live", "scheduled"].includes(e.status);

/** What a tab needs, only when it shows: the source needs some seconds. Undefined: not here yet. */
const kept = new Map();
function later(path, here) {
  const k = kept.get(path) ?? { at: 0 };
  kept.set(path, k);
  if (!k.busy && Date.now() - k.at > 60_000) {
    k.busy = true;
    const page = location.hash;
    const mine = () => location.hash === page && kept.get(path) === k && here();
    api(path).then((data) => {
      Object.assign(k, { data, at: Date.now(), busy: false });
      if (mine()) show();
    }, (e) => {
      k.busy = false;
      if (mine() && !k.data) (main.replaceChildren(), showError(e));
    });
  }
  return k.data;
}

const comp = { id: "", tab: "matches" };

/** One tab for each subject. */
async function leaguePage(id) {
  if (comp.id !== id) Object.assign(comp, { id, tab: "matches" });
  const l = league(id);
  const list = [["matches", "Matches"], ["results", "Results"], l.standings && ["standings", "Standings"], l.playoffs && ["playoffs", "Playoffs"], l.stats && ["stats", "Statistics"]].filter(Boolean);
  tabs(list.map(([tab, name]) => ({ name, on: comp.tab === tab, go: () => ((comp.tab = tab), show()) })));
  const data = await api(`league?id=${encodeURIComponent(id)}`);
  return [h("section", { className: "card" }, leagueHead(id)), leagueTab[comp.tab](id, data)];
}

/** The matches below their day. */
function byDay(events) {
  const days = Map.groupBy(events, (e) => isoDate(startOf(e)));
  return [...days].map(([, list]) => [
    h("h2", {}, startOf(list[0]).toLocaleDateString([], { weekday: "long", day: "numeric", month: "long" })),
    h("section", { className: "card" }, list.map((e) => eventRow(e))),
  ]);
}

const leagueTab = {
  matches: (_, { events }) => {
    const next = events.filter(isOpen).slice(0, 100);
    return next.length ? byDay(next) : empty("No matches in the calendar now.");
  },
  results: (_, { events }) => {
    const past = events.filter((e) => !isOpen(e)).reverse().slice(0, 100);
    return past.length ? byDay(past) : empty("No results now.");
  },
  standings: (_, { tables, source }) => {
    if (tables.length) credits.add(source);
    return tables.length ? leagueTables(tables) : empty("No standings now.");
  },
  playoffs: (id) => {
    const d = later(`playoffs?id=${encodeURIComponent(id)}`, () => comp.id === id && comp.tab === "playoffs");
    if (!d) return empty("Loading…");
    return d.rounds.length ? [h("h2", {}, `Playoffs ${d.year}`), d.rounds.map((r) => [h("h3", { className: "phase" }, r.name), r.series.map((x) => series(r, x))])] : empty("No playoffs now.");
  },
  stats: (id) => {
    const d = later(`leaders?id=${encodeURIComponent(id)}`, () => comp.id === id && comp.tab === "stats");
    if (!d) return empty("Loading…");
    credits.add(d.source);
    return d.leaders.length ? d.leaders.map(best) : empty("No statistics now.");
  },
};

let view = "Conference";

/** The tables of a league. An American one has a button for its conferences, its divisions and all teams. */
function leagueTables(tables, teams = []) {
  const { views, shown, list } = tablesOf(tables, view);
  return [views.length > 1 && chips(views.map((name) => ({ name, on: name === shown, go: () => ((view = name), show()) }))),
    list.map((t) => standing(t, teams))];
}

/** A table with the colour of each place, for example for the relegation, and what the colours say. `teams`: those of this page. */
function standing(t, teams) {
  const mine = ids();
  const kind = (id) => (id && teams.includes(id) ? "this" : mine.has(id) ? "me" : "");
  const mark = (color) => {
    const i = h("i", { className: "zone" });
    if (color) i.style.background = color;
    return i;
  };
  const zones = new Map(t.rows.filter((r) => r.zone && r.color).map((r) => [r.zone, r.color]));
  return [h("h2", {}, t.name), h("section", { className: "card scroll" }, h("table", {},
    h("tr", {}, h("th", {}, "#"), h("th"), t.columns.map((c) => h("th", {}, c))),
    t.rows.map((r, i) => h("tr", { className: kind(r.id), title: r.zone }, h("td", { className: "place" }, mark(r.color), String(i + 1)),
      h("td", {}, h(r.id ? "a" : "span", { className: "who", href: r.id && link("team", r.id) }, logo(r.logo, r.name, 20), r.name)), r.values.map((v) => h("td", {}, v))))),
  zones.size > 0 && h("div", { className: "zones" }, [...zones].map(([name, color]) => h("span", {}, mark(color), name))))];
}

/** A list of the best players. */
const best = (c) => [h("h2", {}, c.name), h("section", { className: "card" }, h("table", {},
  c.rows.map((r, i) => h("tr", {}, h("td", {}, String(i + 1)),
    h("td", {}, h(r.id ? "a" : "span", { href: r.id && link("team", r.id), className: "who" }, r.logo && logo(r.logo, r.team || r.name, 24), h("span", {}, r.name, r.team && h("small", { className: "sub" }, r.team)))),
    h("td", {}, h("b", {}, r.value))))))];

const opened = new Set();

/** The 2 teams with their games won. A click shows the games. */
function series(round, s) {
  if (s.games.length === 1) return h("section", { className: "card" }, eventRow(s.games[0], true));
  for (const g of s.games) credits.add(g.source);
  const key = `${round.name} ${s.home.id} ${s.away.id}`;
  const over = /\bwins?\b/.test(s.note);
  const side = (t, n, other) => h("div", { className: `side${over && n < other ? " lost" : ""}` }, logo(t.logo, t.name, 20), h("span", {}, t.name), h("b", {}, String(n)));
  return h("details", { className: "card series", open: opened.has(key), ontoggle: (ev) => (ev.target.open ? opened.add(key) : opened.delete(key)) },
    h("summary", {}, side(s.home, s.wins[0], s.wins[1]), side(s.away, s.wins[1], s.wins[0]), h("div", { className: "lead" }, s.note || `${s.games.length} games`)),
    s.games.map((g) => eventRow(g, true)));
}

const squad = { id: "", tab: "matches" };

async function teamPage(id) {
  if (squad.id !== id) Object.assign(squad, { id, tab: "matches" });
  const { team, events, leagues = [], standings, stats } = await api(`team?id=${encodeURIComponent(id)}`);
  const list = [["matches", "Matches"], ["results", "Results"], standings && ["standings", "Standings"], stats && ["stats", "Statistics"]].filter(Boolean);
  tabs(list.map(([tab, name]) => ({ name, on: squad.tab === tab, go: () => ((squad.tab = tab), show()) })));
  const here = (tab) => () => squad.id === id && squad.tab === tab;
  const content = {
    matches: () => {
      const next = events.filter(isOpen).slice(0, 40);
      return next.length ? groups(next, true) : empty("No matches in the calendar for this team now.");
    },
    results: () => {
      const past = events.filter((e) => !isOpen(e)).reverse().slice(0, 40);
      return past.length ? groups(past, true) : empty("No results now.");
    },
    standings: () => {
      const d = later(`team/tables?id=${encodeURIComponent(id)}`, here("standings"));
      if (!d) return empty("Loading…");
      return d.leagues.length ? d.leagues.map((l) => (credits.add(l.source), leagueTables(l.tables.map((t) => ({ ...t, name: tableName(league(l.league).name, t.name) })), [id]))) : empty("No standings now.");
    },
    stats: () => {
      const d = later(`team/stats?id=${encodeURIComponent(id)}`, here("stats"));
      if (!d) return empty("Loading…");
      if (!d.groups.length && !d.leaders.length) return empty("No statistics now.");
      return [h("p", { className: "dim" }, league(d.league).name),
        d.groups.map((g) => [h("h2", {}, g.name), h("section", { className: "card" }, g.rows.map((r) => h("div", { className: "set fact" }, h("span", { className: "grow" }, r.name), h("b", {}, r.value))))]), d.leaders.map(best)];
    },
  };
  return [
    h("section", { className: "card league" }, logo(team.logo, team.name, 48), h("h1", { className: "grow" }, team.name),
      marks("team", id, team.name)),
    leagues.length > 0 && h("div", { className: "chips", role: "group", "aria-label": "Competitions" }, leagues.map((l) => h("a", { className: "chip", href: link("league", l) }, leagueLogo(league(l), 18, icon(league(l).sport)), league(l).name))),
    content[squad.tab](),
  ];
}

async function searchPage(q) {
  tabs([{ name: "Search", on: true }]);
  if (!q || q.length < 2) {
    $("search").q.focus();
    return [empty("Write the name of a team, player or competition.")];
  }
  const r = await api(`search?q=${encodeURIComponent(q)}`);
  return [
    r.leagues.length > 0 && [h("h2", {}, "Competitions"), h("section", { className: "card" }, r.leagues.map((l) => leagueHead(l.id)))],
    r.teams.length > 0 && [h("h2", {}, "Teams and players"), h("section", { className: "card" }, r.teams.map((t) =>
      h("div", { className: "league" }, logo(t.logo, t.name, 28), h("a", { href: link("team", t.id) }, h("b", {}, t.name), h("small", {}, league(t.league).name)), marks("team", t.id, t.name))))],
    !r.leagues.length && !r.teams.length && empty(`Nothing found for “${q}”.`),
  ];
}

function settingsPage() {
  tabs([{ name: "Notifications", href: "#/settings", on: true }, { name: "Sources", href: "#/sources" }]);
  // After an error, `undo` shows the setting that the server still has.
  const save = (change, undo) => run(async () => {
    try {
      setMe(await api("settings", change));
    } catch (e) {
      undo();
      throw e;
    }
  });
  const minutes = h("select", { "aria-label": "Minutes before the start", disabled: !state.settings.reminder, onchange: ({ target }) => save({ reminder_minutes: +target.value }, () => (target.value = String(state.settings.reminder_minutes))) },
    [5, 10, 15, 30, 60, 120].map((m) => h("option", { value: m, selected: m === state.settings.reminder_minutes }, m % 60 ? `${m} min` : `${m / 60} h`)));
  return [
    h("p", { className: "dim" }, "These switches are for the notifications of the Android app. They apply to each favorite with its bell on."),
    h("section", { className: "card" }, SETTINGS.map(([key, name, text]) =>
      h("label", { className: "set" }, h("div", { className: "grow" }, name, h("small", {}, text)), key === "reminder" && minutes,
        h("input", { type: "checkbox", className: "switch", role: "switch", checked: state.settings[key], onchange: ({ target }) => {
          const follow = () => key === "reminder" && (minutes.disabled = !target.checked);
          follow();
          save({ [key]: target.checked }, () => ((target.checked = !!state.settings[key]), follow()));
        } })))),
    h("p", {}, h("a", { className: "chip", href: "/keascore.apk" }, "Download the Android app")),
  ];
}

/** The numbers of one source, and those of each day below. "Refused" is a rate limit or a block. */
function sourceDays(host, days) {
  if (!days.length) return null;
  const sum = (key) => days.reduce((n, d) => n + d[key], 0);
  const [errors, refused] = [sum("errors"), sum("refused")];
  const last = days.find((d) => d.error_at);
  return h("details", { className: "usage" },
    h("summary", { className: "set" }, h("div", { className: "grow" }, host,
      last && h("small", {}, `Last error ${shortDay(new Date(last.error_at))}, ${clock(last.error_at)}: ${last.error}`)),
    h("span", { className: refused ? "live" : "" }, `${sum("requests")} requests, ${errors} errors, ${refused} refused`)),
    h("table", {}, h("tr", {}, ["Day", "", "Requests", "Errors", "Refused"].map((t) => h("th", {}, t))),
      days.map((d) => h("tr", {}, [d.day, "", d.requests, d.errors, d.refused].map((v) => h("td", {}, String(v)))))));
}

async function sourcesPage() {
  tabs([{ name: "Notifications", href: "#/settings" }, { name: "Sources", href: "#/sources", on: true }]);
  const s = await api("sources");
  const now = Date.now();
  const bad = s.checks.filter((c) => !c.ok);
  return [
    h("p", { className: "dim" }, `${s.events} events, ${s.teams} teams. ${s.checks.length} events compared with a second source, ${bad.length} different.`),
    h("section", { className: "card" }, s.hosts.map((x) => h("div", { className: "set" }, h("div", { className: "grow" }, x.host,
      h("small", { className: x.blocked_until > now ? "live" : "" }, x.blocked_until > now ? `Waits until ${clock(x.blocked_until)}: ${x.last_error}` : x.last ? `Last request ${clock(x.last)}` : "Not used yet")),
      h("span", {}, `${x.today} of ${x.per_day} today`)))),
    h("h2", {}, "Requests of the last 30 days"),
    h("section", { className: "card" }, s.hosts.map(({ host }) => sourceDays(host, s.history.filter((d) => d.host === host)))),
    h("h2", {}, "Differences"),
    bad.length ? h("section", { className: "card" }, bad.map((c) => h("a", { className: "set", href: link("event", c.event_id) }, h("div", { className: "grow" }, c.title, h("small", {}, `${league(c.league).name} · ${shortDay(new Date(c.start))} · ${c.source}: ${c.note}`))))) : empty("The sources agree."),
  ];
}

// ----- Router -----

const NAV = [["", "Favorites", "star"], ["matches", "Matches", "list"], ["leagues", "Competitions", "cup"], ["settings", "Settings", "cog"]];
const pages = { "": favoritesPage, matches: matchesPage, leagues: leaguesPage, event: eventPage, league: leaguePage, team: teamPage, search: searchPage, settings: settingsPage, sources: sourcesPage };
let turn = 0;
let shown = "";

async function show() {
  const mine = ++turn;
  // Old links to #/favorites open the start page.
  const [page = "", arg = ""] = location.hash.replace(/^#\/?(favorites$)?/, "").split("/");
  const id = decodeURIComponent(arg);
  $("nav").replaceChildren(...NAV.map(([key, name, i]) => h("a", { href: `#/${key}`, "aria-current": (key === page || (key === "settings" && page === "sources")) && "page" }, icon(i), name)));
  try {
    if (!state.leagues.length) {
      const [all, me] = await Promise.all([api("leagues"), api("me")]);
      Object.assign(state, all);
      setMe(me);
    }
    credits.clear();
    if (shown !== location.hash) kept.clear();
    const content = await (pages[page] ?? favoritesPage)(id);
    if (mine !== turn) return; // a newer page is on its way
    main.replaceChildren(...[content, credit()].flat(Infinity).filter(Boolean));
  } catch (e) {
    if (mine !== turn) return;
    if (shown !== location.hash) main.replaceChildren();
    showError(e);
  }
  if (shown !== location.hash) scrollTo(0, 0);
  shown = location.hash;
}

$("cog").append(icon("cog"));
$("apk").append(icon("download"));
// Only a server with a published app shows the button.
api("android").then(({ version_name }) => {
  const text = `Download the Android app (${version_name})`;
  Object.assign($("apk"), { title: text, ariaLabel: text, hidden: false });
}).catch(() => {});
$("search").addEventListener("submit", (ev) => {
  ev.preventDefault();
  location.hash = `#/search/${encodeURIComponent(ev.target.q.value.trim())}`;
});
addEventListener("hashchange", show);
const refresh = () => {
  const page = location.hash.replace(/^#\/?/, "").split("/")[0];
  if (!document.hidden && ["", "favorites", "matches", "event", "league", "team"].includes(page)) show();
};
setInterval(refresh, 30_000);
document.addEventListener("visibilitychange", refresh);
show();
