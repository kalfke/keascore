// The clicks of the web app, with a small imitation of the page and the server. No browser is needed.
import assert from "node:assert/strict";
import { test } from "node:test";

class Node {
  constructor(tag) {
    Object.assign(this, { tag, children: [], attributes: {}, listeners: {}, style: {}, parent: null });
  }
  setAttribute(k, v) { this.attributes[k] = String(v); }
  addEventListener(k, f) { this.listeners[k] = f; }
  append(...list) { for (const c of list) { if (c instanceof Node) c.parent = this; this.children.push(c); } }
  prepend(c) { c.parent = this; this.children.unshift(c); }
  replaceChildren(...list) { this.children = []; this.append(...list); }
  replaceWith() {}
  remove() { if (this.parent) this.parent.children = this.parent.children.filter((c) => c !== this); }
  querySelector() { return null; }
  scrollIntoView() {}
  all() { return this.children.flatMap((c) => (c instanceof Node ? [c, ...c.all()] : [])); }
  get text() { return this.children.map((c) => (c instanceof Node ? c.text : c)).join(" "); }
  find(label) { return this.all().find((n) => n.attributes["aria-label"] === label); }
}

const page = Object.fromEntries(["main", "tabs", "nav", "cog", "apk", "search"].map((id) => [id, new Node(id)]));
const now = Date.now();
const side = (id, name) => ({ id, name, logo: "", score: "", periods: [], winner: false });
const match = (id, status, start) => ({
  id, status, start, league: "l", sport: "soccer", kind: "match", clock: "", tbd: null, name: "", group: "", venue: "", field: [],
  home: side("h", "Home"), away: side("a", "Away"),
});
let me, sent, fail, navigate, timer, game, details = null;
page.search.q = { focus() {}, value: "" };
const answers = {
  leagues: () => ({ sports: [{ id: "soccer", name: "Soccer" }], leagues: [{ id: "l", name: "League", sport: "soccer", country: "", rank: 1, standings: true, stats: true, logo: "https://a.espncdn.com/l.png" }, { id: "p", name: "Pro", sport: "soccer", country: "", rank: 2, playoffs: true, logo: "" }] }),
  me: () => me,
  sync: () => ({ events: [match("next", "scheduled", now + 36e5), match("past", "finished", now - 864e5), match("today", "finished", now - 1), match("live", "live", now), match("old", "finished", now - 2 * 864e5)] }),
  league: () => ({ events: [match("past", "finished", now - 864e5), match("next", "scheduled", now + 36e5)], tables: [] }),
  leaders: () => ({ leaders: [{ name: "Goals", rows: [{ id: "h", name: "Scorer", team: "Home", logo: "", value: "15" }] }] }),
  event: () => ({ event: game, weekend: [] }),
  details: () => ({ details }),
  search: () => ({ leagues: [{ id: "l" }], teams: [{ id: "h", name: "Home", logo: "", league: "l" }] }),
  sources: () => ({ events: 5, teams: 2, checks: [{ ok: false, event_id: "next", title: "Home - Away", league: "l", start: now, source: "S", note: "other time" }],
    history: [{ host: "b.example", day: "2026-12-28", requests: 9, errors: 1, refused: 2, error: "HTTP 429", error_at: now }, { host: "b.example", day: "2026-12-27", requests: 5, errors: 0, refused: 0, error: "", error_at: 0 }],
    hosts: [{ host: "a.example", today: 1, per_day: 9, last: now, blocked_until: 0 }, { host: "b.example", today: 9, per_day: 9, last: now, blocked_until: now + 6e4, last_error: "HTTP 429" }] }),
  day: () => ({ live: { soccer: 1 }, events: [match("live", "live", now), match("later", "scheduled", now + 1)] }),
  team: () => ({ team: { id: "h", name: "Home", logo: "", sport: "soccer" }, events: [] }),
};

Object.assign(globalThis, {
  Node,
  document: {
    hidden: false, getElementById: (id) => page[id] ?? page.main.all().find((n) => n.attributes.id === id) ?? null,
    createElement: (t) => new Node(t), createElementNS: (_, t) => new Node(t), addEventListener() {},
  },
  location: { hash: "" }, matchMedia: () => ({ matches: false }), addEventListener(k, f) { if (k === "hashchange") navigate = f; }, scrollTo() {},
  setInterval(f) { timer = f; },
  fetch: async (url, options) => {
    const path = url.replace("/api/v1/", "").split("?")[0];
    const reply = (status, body) => ({ ok: status === 200, status, json: async () => body });
    if (!options) return answers[path] ? reply(200, answers[path]()) : reply(404, {});
    const body = JSON.parse(options.body);
    sent.push(body);
    if (fail) return reply(500, { error: "No space left" });
    if (path === "settings") return reply(200, structuredClone(Object.assign(me, { settings: { ...me.settings, ...body } })));
    me.follows = me.follows.filter((f) => f.id !== body.id);
    if (body.on) me.follows.push({ name: "", logo: "", sport: "soccer", notify: true, ...body });
    return reply(200, structuredClone(me));
  },
});
me = { follows: [{ kind: "team", id: "h", name: "Home", logo: "", sport: "soccer", notify: true }], settings: {} };
sent = [];
const settle = () => new Promise((r) => setTimeout(r, 20));
await import("../../static/app.js");
await settle();

const click = async (label) => {
  const calls = [];
  const button = page.main.find(label);
  assert.ok(button, `${label} is on the page`);
  await button.listeners.click({ preventDefault: () => calls.push("default"), stopPropagation: () => calls.push("stop") });
  await settle();
  assert.deepEqual(calls, ["default", "stop"], "the click does not open the link below");
  return sent.at(-1);
};
const pressed = (label) => page.main.find(label)?.attributes["aria-pressed"];
const open = async (hash) => { location.hash = hash; navigate(); await settle(); };
const stars = () => page.main.all().filter((n) => /^(Unf|F)ollow /.test(n.attributes["aria-label"] ?? ""));
const tab = async (n) => { page.tabs.children[n].listeners.click(); await settle(); };

test("the app starts with the favorites, and they are first in the navigation", () => {
  const [first, second] = page.nav.children;
  assert.deepEqual([first.text.trim(), second.text.trim()], ["Favorites", "Matches"]);
  assert.equal(first.attributes["aria-current"], "page");
  assert.equal(second.attributes["aria-current"], undefined);
  assert.match(page.main.text, /Home/);
});

test("the favorites have no star", async () => {
  assert.equal(stars().length, 0, "matches");
  await tab(1);
  assert.equal(stars().length, 0, "teams");
  await tab(0);
});

test("a match that ended today stays above the results, which are those of yesterday", () => {
  const order = page.main.all().filter((n) => n.tag === "h2" || n.attributes.href?.startsWith("#/event/"))
    .map((n) => n.attributes.href?.slice(8) ?? n.text);
  assert.deepEqual(order.filter((x) => ["today", "live", "next"].includes(x)), ["today", "live", "next"]);
  assert.ok(!order.includes("Live"));
  assert.deepEqual(order.slice(-2), ["Results", "past"]);
  assert.ok(!order.includes("old"));
});

test("a league has its logo", () => {
  assert.ok(page.main.all().some((n) => n.attributes.src?.includes("l.png")));
});

test("each match of the favorites has its bell, also after its end", async () => {
  const label = "Notifications for Home - Away";
  const bells = () => page.main.all().filter((n) => n.attributes["aria-label"] === label);
  const rows = page.main.all().filter((n) => n.attributes.href?.startsWith("#/event/"));
  assert.equal(bells().length, rows.length);
  const over = rows.findIndex((n) => n.attributes.href.endsWith("today"));
  const press = async () => {
    await bells()[over].listeners.click({ preventDefault() {}, stopPropagation() {} });
    await settle();
    return sent.at(-1);
  };
  const states = () => bells().map((b) => b.attributes["aria-pressed"]);
  assert.ok(states().every((x) => x === "true"), "the end changes no bell");
  assert.deepEqual(await press(), { kind: "event", id: "today", notify: false, on: true });
  assert.deepEqual(states().map((x, i) => x === (i === over ? "false" : "true")), rows.map(() => true));
  assert.deepEqual(await press(), { kind: "event", id: "today", notify: true, on: false });
  assert.ok(states().every((x) => x === "true"));
});

test("the bell and the star of a team are separate", async () => {
  await tab(1);
  const bell = "Notifications for Home";
  const off = await click(bell);
  assert.deepEqual([off.id, off.on, off.notify], ["h", true, false]);
  assert.equal(pressed(bell), "false");
  assert.ok(page.main.find(bell), "still a favorite");
  await tab(0);
  assert.equal(pressed("Notifications for Home - Away"), "false", "its matches are silent too");
  await open("#/team/h");
  assert.equal(pressed("Unfollow Home"), "true");
  assert.equal((await click("Unfollow Home")).on, false);
  assert.equal(page.main.find(bell), undefined, "no bell without the star");
});

test("a new favorite competition starts with its bell on", async () => {
  await open("#/leagues");
  assert.equal(page.main.find("Notifications for League"), undefined);
  await click("Follow League");
  assert.equal(pressed("Notifications for League"), "true");
});

test("a page with only old results says that there are no matches", async () => {
  const { sync } = answers;
  answers.sync = () => ({ events: [match("old", "finished", now - 3 * 864e5)] });
  await open("");
  assert.match(page.main.text, /No matches now/);
  answers.sync = sync;
  await open("#/leagues");
});

test("an error of the server is on the page, and the bell stays", async () => {
  fail = true;
  await click("Notifications for League");
  await click("Unfollow League");
  fail = false;
  assert.match(page.main.text, /No space left/);
  assert.equal(pressed("Notifications for League"), "true");
});

test("the matches of a day, with the filter for live ones", async () => {
  await open("#/matches");
  const rows = () => page.main.all().filter((n) => n.attributes.href?.startsWith("#/event/")).map((n) => n.attributes.href.slice(8));
  assert.deepEqual(rows(), ["live", "later"]);
  const chip = (name) => page.main.all().find((n) => n.attributes.class === "chip" && n.text.trim() === name);
  await chip("Live").listeners.click();
  await settle();
  assert.deepEqual(rows(), ["live"]);
  await chip("All").listeners.click();
  await settle();
  await page.main.find("One week on").listeners.click();
  await settle();
  assert.ok(chip("Today"), "a way back to today");
  await chip("Today").listeners.click();
  await settle();
  assert.equal(chip("Today"), undefined);
});

test("a match page shows the score first, and then the details", async () => {
  game = { ...match("m", "live", now), seq: 1, incidents: [{ clock: "5'", kind: "goal", home: true, player: "Scorer" }, { clock: "7'", kind: "cancelled_goal", home: false, player: "Late" }], round: "", tv: "" };
  Object.assign(game.home, { score: "1" });
  Object.assign(game.away, { score: "0" });
  await open("#/event/m");
  assert.match(page.main.text, /1 - 0/);
  assert.match(page.main.text, /Scorer/);
  assert.match(page.main.text, /7' ⚽ ✕ Goal cancelled: Late/);
  assert.doesNotMatch(page.main.text, /Statistics/);
  const player = (name) => ({ number: "9", name, position: "F", changed: false });
  details = { stats: [{ name: "shotsOnTarget", home: "3", away: "1" }], plays: [], attendance: "0",
    lineups: [{ home: true, formation: "4-4-2", starters: [player("First")], bench: [player("Second")] }] };
  game = { ...game, seq: 2 };
  await open("#/event/m");
  for (const text of [/Shots on target/, /4-4-2/, /First/, /Second/]) assert.match(page.main.text, text);
  assert.doesNotMatch(page.main.text, /Attendance/);
});

test("a golf page has a leaderboard with a star for each player", async () => {
  const entry = { id: "golf:1", pos: "1", name: "Rory", flag: "", score: "-5", detail: "Thru 9" };
  game = { ...match("g", "live", now), home: null, away: null, sport: "golf", kind: "tournament", name: "Open", field: [entry], incidents: [], seq: 1 };
  details = null;
  await open("#/event/g");
  assert.match(page.main.text, /Leaderboard/);
  assert.equal(pressed("Follow Rory"), "false");
});

test("search, the sources and a table", async () => {
  await open("#/search/ho");
  assert.match(page.main.text, /Teams and players/);
  await open("#/search");
  assert.match(page.main.text, /Write the name/);
  await open("#/sources");
  for (const text of [/HTTP 429/, /1 of 9 today/, /other time/, /14 requests, 1 errors, 2 refused/, /2026-12-27/]) assert.match(page.main.text, text);
});

test("a competition has one tab for each subject", async () => {
  answers.league = () => ({ events: [match("past", "finished", now - 864e5), match("next", "scheduled", now + 36e5)],
    tables: [{ name: "Table", columns: ["P"], rows: [{ id: "h", name: "Home", logo: "", values: ["42"] }] }] });
  await open("#/league/l");
  const names = () => page.tabs.children.map((n) => n.text.trim());
  const events = () => page.main.all().filter((n) => n.attributes.href?.startsWith("#/event/")).map((n) => n.attributes.href.slice(8));
  assert.deepEqual(names(), ["Matches", "Results", "Standings", "Statistics"]);
  assert.deepEqual(events(), ["next"]);
  await tab(1);
  assert.deepEqual(events(), ["past"]);
  await tab(2);
  assert.deepEqual(events(), []);
  assert.match(page.main.text, /42/);
  await tab(3);
  await settle();
  for (const text of [/Goals/, /Scorer/, /15/]) assert.match(page.main.text, text);
  assert.doesNotMatch(page.main.text, /42|Loading/);
  // Another page, and back: it starts with the matches.
  await open("#/league/other");
  assert.deepEqual(names(), ["Matches", "Results"]);
  await open("#/league/l");
  assert.deepEqual(events(), ["next"]);
});

test("a backup source has a visible link, only where its data is", async () => {
  const credit = () => page.main.all().filter((n) => n.attributes.href?.startsWith("https://")).map((n) => n.attributes.href);
  const good = [answers.league, answers.leaders];
  answers.league = () => ({ events: [match("next", "scheduled", now + 36e5)], source: "SportScore",
    tables: [{ name: "Table", columns: ["P"], rows: [{ id: "", name: "Unknown", logo: "", values: ["42"] }] }] });
  answers.leaders = () => ({ ...good[1](), source: "NHL" });
  await open("#/league/l");
  assert.deepEqual(credit(), []);
  await tab(2);
  assert.deepEqual(credit(), ["https://sportscore.com/"]);
  assert.match(page.main.text, /Powered by SportScore/);
  // A team without an id has no page.
  assert.ok(!page.main.all().some((n) => n.attributes.href?.startsWith("#/team/")));
  await tab(3);
  await settle();
  assert.deepEqual(credit(), ["https://www.nhl.com/"]);
  answers.league = () => ({ events: [{ ...match("next", "live", now), source: "SportScore" }], tables: [] });
  await open("#/league/other");
  assert.deepEqual(credit(), ["https://sportscore.com/"]);
  [answers.league, answers.leaders] = good;
});

test("the places of a table have their colour and its meaning", async () => {
  const good = answers.league;
  const row = (id, color, zone) => ({ id, name: id, logo: "", values: ["1"], color, zone });
  answers.league = () => ({ events: [], tables: [{ name: "T", columns: ["P"], rows: [row("a", "#81D6AC", "Champions League"), row("b", "#81D6AC", "Champions League"), row("c", "", ""), row("d", "#FF7F84", "Relegation")] }] });
  await open("#/league/zones");
  await open("#/league/l");
  await tab(2);
  const zones = page.main.all().filter((n) => n.attributes.class === "zone").map((n) => n.style.background);
  assert.deepEqual(zones, ["#81D6AC", "#81D6AC", undefined, "#FF7F84", "#81D6AC", "#FF7F84"]);
  assert.equal(page.main.text.match(/Champions League/g).length, 1);
  answers.league = good;
});

test("the playoffs show each series, and its games", async () => {
  const g = (id) => ({ ...match(id, "finished", now), source: "" });
  const series = (games, note) => ({ home: side("h", "Home"), away: side("a", "Away"), wins: [4, 1], note, games });
  answers.playoffs = () => ({ year: 2026, rounds: [{ name: "Finals", series: [series([g("g1"), g("")], "HOM wins series 4-1")] }, { name: "Play-In", series: [series([g("one")], "")] }] });
  await open("#/league/po");
  const tabs = page.tabs.children.map((n) => n.text.trim());
  assert.ok(!tabs.includes("Playoffs"));
  await open("#/league/p");
  await tab(2);
  await settle();
  for (const text of [/Playoffs 2026/, /Finals/, /HOM wins series 4-1/, /Play-In/]) assert.match(page.main.text, text);
  assert.equal(page.main.all().filter((n) => n.tag === "details").length, 1);
  assert.deepEqual(page.main.all().map((n) => n.attributes.href).filter((x) => x?.startsWith("#/event/")), ["#/event/g1", "#/event/one"]);
});

test("a team has tabs, and links to its competitions", async () => {
  const good = answers.team;
  const row = (id) => ({ id, name: id, logo: "", values: ["42"], color: "", zone: "" });
  answers.team = () => ({ team: { id: "h", name: "Home", logo: "", sport: "soccer" }, leagues: ["l"], standings: true, stats: true,
    events: [match("past", "finished", now - 864e5), match("next", "scheduled", now + 36e5)] });
  answers["team/tables"] = () => ({ leagues: [{ league: "l", source: "", tables: [{ name: "Group B", columns: ["P"], rows: [row("h"), row("x")] }] }] });
  answers["team/stats"] = () => ({ league: "l", groups: [{ name: "Offense", rows: [{ name: "Goals", value: "77" }] }], leaders: [{ name: "Assists", rows: [{ id: "", name: "Palmer", team: "", logo: "", value: "5" }] }] });
  await open("#/team/h");
  const hrefs = () => page.main.all().map((n) => n.attributes.href).filter(Boolean);
  assert.deepEqual(page.tabs.children.map((n) => n.text.trim()), ["Matches", "Results", "Standings", "Statistics"]);
  assert.ok(hrefs().includes("#/league/l"));
  assert.ok(hrefs().includes("#/event/next") && !hrefs().includes("#/event/past"));
  await tab(1);
  assert.ok(hrefs().includes("#/event/past") && !hrefs().includes("#/event/next"));
  await tab(2);
  await settle();
  assert.match(page.main.text, /League · Group B/);
  // "h" is also a favorite, but on its own page it has the colour of this page.
  assert.deepEqual(page.main.all().filter((n) => n.tag === "tr").map((n) => n.attributes.class).filter(Boolean), ["this"]);
  await tab(3);
  await settle();
  for (const text of [/Offense/, /77/, /Palmer/]) assert.match(page.main.text, text);
  answers.team = good;
  await open("#/team/player");
  assert.deepEqual(page.tabs.children.map((n) => n.text.trim()), ["Matches", "Results"]);
});

test("an American league has a button for each view of its tables", async () => {
  const good = answers.league;
  const table = (view, name) => ({ view, name, columns: ["W"], rows: [{ id: name, name: `Team ${name}`, logo: "", values: ["1"], color: "", zone: "" }] });
  answers.league = () => ({ events: [], tables: [table("Conference", "East"), table("Conference", "West"), table("Division", "Pacific"), table("Overall", "NHL")] });
  const titles = () => page.main.all().filter((n) => n.tag === "h2").map((n) => n.text);
  const press = async (name) => {
    page.main.all().find((n) => n.attributes.class === "chip" && n.text === name).listeners.click();
    await settle();
  };
  await open("#/league/other");
  await open("#/league/l");
  await tab(2);
  assert.deepEqual(titles(), ["East", "West"]);
  await press("Division");
  assert.deepEqual(titles(), ["Pacific"]);
  await press("Overall");
  assert.deepEqual(titles(), ["NHL"]);
  // A league without this view starts with its first one.
  answers.league = () => ({ events: [], tables: [table("League", "AL"), table("Division", "AL East")] });
  await open("#/league/other");
  await open("#/league/l");
  await tab(2);
  assert.deepEqual(titles(), ["AL"]);
  await press("League");
  answers.league = good;
});

test("a table marks only the favorites, and on a team page also that team", async () => {
  const good = [answers.league, answers.team];
  const row = (id) => ({ id, name: id || "Other", logo: "", values: ["1"], color: "", zone: "" });
  const tables = [{ name: "T", columns: ["P"], rows: [row("rival"), row(""), row("x")] }];
  answers.league = () => ({ events: [], tables });
  answers.team = () => ({ team: { id: "rival", name: "Rival", logo: "", sport: "soccer" }, events: [], standings: true });
  answers["team/tables"] = () => ({ leagues: [{ league: "l", source: "", tables }] });
  const marked = () => page.main.all().filter((n) => ["me", "this"].includes(n.attributes.class)).length;
  await open("#/team/rival");
  await tab(2);
  await settle();
  assert.equal(marked(), 1);
  await open("#/league/other");
  await open("#/league/l");
  await tab(2);
  assert.match(page.main.text, /rival/);
  assert.equal(marked(), 0);
  [answers.league, answers.team] = good;
});

test("a match has the standings with its two teams", async () => {
  const row = (id) => ({ id, name: id, logo: "", values: ["1"], color: "", zone: "" });
  me.follows.push({ kind: "team", id: "fav", name: "Fav", logo: "", sport: "soccer", notify: false });
  answers.me = () => structuredClone(me);
  answers["event/tables"] = () => ({ league: "l", source: "", tables: [{ name: "Table", columns: ["P"], rows: [row("x"), row("h"), row("fav"), row("a")] }] });
  game = { ...match("m1", "scheduled", now + 36e5), tv: "", round: "", incidents: [], seq: 1 };
  await open("#/event/m1");
  assert.deepEqual(page.tabs.children.map((n) => n.text.trim()), ["Match", "Standings", "League"]);
  assert.match(page.main.text, /Information/);
  await tab(1);
  await settle();
  const rows = page.main.all().filter((n) => n.tag === "tr").slice(1).map((n) => n.attributes.class || "");
  assert.deepEqual([rows[0], rows[1], rows[3]], ["", "this", "this"]);
  assert.match(page.main.text, /League · Table/);
  assert.doesNotMatch(page.main.text, /Information/);
  // Another match starts with its own page.
  await open("#/event/m2");
  assert.match(page.main.text, /Information/);
  // A competition without a table
  game = { ...game, league: "p" };
  await open("#/event/m3");
  assert.deepEqual(page.tabs.children.map((n) => n.text.trim()), ["Pro"]);
  me.follows = me.follows.filter((f) => f.id !== "fav");
});

test("an open page gets new scores, and a hidden one asks for nothing", async () => {
  const good = [answers.league, answers.team];
  let score = "0";
  const live = () => ({ ...match("live", "live", now), home: { ...side("h", "Home"), score } });
  answers.league = () => ({ events: [live()], tables: [] });
  answers.team = () => ({ team: { id: "h", name: "Home", logo: "", sport: "soccer" }, events: [live()] });
  const shown = () => page.main.all().find((n) => n.attributes.class === "live" && n.tag === "b").text;
  for (const hash of ["#/league/fresh", "#/team/fresh"]) {
    score = "0";
    await open(hash);
    assert.equal(shown(), "0");
    score = "3";
    document.hidden = true;
    timer();
    await settle();
    assert.equal(shown(), "0");
    document.hidden = false;
    timer();
    await settle();
    assert.equal(shown(), "3", hash);
  }
  [answers.league, answers.team] = good;
});

test("the games of a series stay open after new scores", async () => {
  await open("#/league/p");
  await tab(2);
  await settle();
  const box = () => page.main.all().find((n) => n.tag === "details");
  box().listeners.toggle({ target: { open: true } });
  timer();
  await settle();
  assert.equal(box().attributes.open ?? box().open, "");
  box().listeners.toggle({ target: { open: false } });
  timer();
  await settle();
  assert.equal(box().attributes.open, undefined);
});

test("the statistics show an error, and the next try can work", async () => {
  const good = answers.leaders;
  delete answers.leaders;
  await open("#/league/l");
  await tab(3);
  await settle();
  assert.match(page.main.text, /The server answered 404/);
  answers.leaders = good;
  await tab(3);
  await settle();
  assert.match(page.main.text, /Scorer/);
});

test("a switch of the settings changes only itself", async () => {
  await open("#/settings");
  const input = page.main.all().find((n) => n.tag === "input");
  input.listeners.change({ target: { checked: false } });
  const minutes = page.main.all().find((n) => n.tag === "select");
  assert.equal(minutes.disabled, true, "without the reminder, its time has no use");
  await settle();
  assert.deepEqual(sent.at(-1), { reminder: false });
  input.listeners.change({ target: { checked: true } });
  assert.equal(minutes.disabled, false);
  minutes.listeners.change({ target: { value: "60" } });
  await settle();
  assert.deepEqual(sent.at(-1), { reminder_minutes: 60 });
});

test("a switch goes back when the server does not save the change", async () => {
  await open("#/settings");
  const [input, minutes] = ["input", "select"].map((t) => page.main.all().find((n) => n.tag === t));
  const [box, list] = [{ checked: false }, { value: "5" }];
  fail = true;
  input.listeners.change({ target: box });
  assert.equal(minutes.disabled, true);
  await settle();
  minutes.listeners.change({ target: list });
  await settle();
  fail = false;
  assert.deepEqual([box.checked, minutes.disabled, list.value], [true, false, "60"]);
  assert.match(page.main.text, /No space left/);
});

test("no download button without a published app", () => {
  assert.notEqual(page.apk.hidden, false);
});

test("a team that is not known yet has no link", async () => {
  game = { ...match("tbd", "scheduled", now + 36e5), home: side("", "TBD"), incidents: [] };
  await open("#/event/tbd");
  const links = page.main.all().filter((n) => n.tag === "a").map((n) => n.attributes.href);
  assert.match(page.main.text, /TBD/);
  assert.deepEqual(links.filter((l) => l?.startsWith("#/team/")), ["#/team/a"]);
});

test("a hockey page has the periods, and a fight card has its fights", async () => {
  game = { ...match("nhl", "live", now), sport: "hockey", incidents: [], home: { ...side("h", "Home"), score: "3", periods: ["1", "2"] }, away: { ...side("a", "Away"), score: "1", periods: ["1"] } };
  await open("#/event/nhl");
  const cells = page.main.all().filter((n) => n.tag === "td").map((n) => n.text.trim());
  assert.deepEqual(cells.filter((c) => /^\d?$/.test(c)).slice(-6), ["1", "2", "3", "1", "", "1"]);

  game = { ...match("ufc", "finished", now), home: null, away: null, name: "UFC 1", kind: "card", sport: "mma", incidents: [], field: [{ id: "", name: "A - B", detail: "Round 2", score: "KO" }] };
  await open("#/event/ufc");
  assert.match(page.main.text, /Fights.*A - B.*Round 2.*KO/);
});

test("a page that does not answer shows the error in place of the old page", async () => {
  const { event } = answers;
  delete answers.event;
  await open("#/event/gone");
  answers.event = event;
  assert.doesNotMatch(page.main.text, /UFC/);
  assert.notEqual(page.main.text.trim(), "");
});
