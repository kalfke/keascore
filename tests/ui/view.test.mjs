// node tests/ui/view.test.mjs
import assert from "node:assert/strict";
import test from "node:test";
import { SETTINGS, addDays, bellChange, byLeague, byStart, notifies, entryDetail, headline, isFollowed, isGray, leaders, isoDate, label, shares, startOf, when } from "../../static/view.js";

const event = (e) => ({ status: "scheduled", clock: "", kind: "match", field: [], start: Date.parse("2027-01-21T05:00Z"), ...e });

test("an event with only a date stays on that date in each time zone", () => {
  assert.equal(isoDate(startOf(event({ tbd: "2027-01-21" }))), "2027-01-21");
});

test("a day step is one day on the calendar, also when the clocks change", () => {
  assert.equal(isoDate(addDays(new Date(2027, 2, 13), 1)), "2027-03-14");
  assert.equal(isoDate(addDays(new Date(2027, 2, 14), 1)), "2027-03-15");
  assert.equal(isoDate(addDays(new Date(2026, 11, 31), 1)), "2027-01-01");
});

test("the state of an event", () => {
  assert.equal(when(event({ tbd: "2027-01-21" })).low, "TBD");
  assert.deepEqual([when(event({ status: "live", clock: "45'" })).low, when(event({ status: "live" })).low], ["45'", "Live"]);
  assert.equal(when(event({ status: "live", sport: "golf", paused: true, clock: "End of round 2" })).live, false);
});

test("followed leagues come first, then the order of the list", () => {
  const leagues = [{ id: "a", rank: 0 }, { id: "b", rank: 1 }, { id: "c", rank: 2 }];
  const events = ["c", "a", "b"].map((league) => event({ league }));
  assert.deepEqual(byLeague(events, leagues, new Set(["b"])).map((g) => g[0]), ["b", "a", "c"]);
});

test("statistics", () => {
  assert.deepEqual(shares("60%", "40%"), [6, 4]);
  assert.deepEqual(shares("0", "0"), [0, 0]);
  assert.deepEqual(shares("-5", "20"), [0, 10]); // rushing yards
  assert.equal(label("wonCorners"), "Won corners");
});

test("what the list shows for each kind of event", () => {
  const race = { kind: "race", name: "Race", group: "Monaco", venue: "Monte Carlo", field: [{ id: "a", pos: "1", name: "Ann", score: "" }, { id: "b", pos: "2", name: "Bo", score: "+3" }] };
  assert.deepEqual(headline(race), { main: "Race", sub: "Monaco" });
  assert.deepEqual(headline({ ...race, group: "Race" }), { main: "Race", sub: "Monte Carlo" });
  assert.equal(leaders({ ...race, status: "scheduled" }), "");
  assert.equal(leaders({ ...race, status: "live" }), "1 Ann · 2 Bo +3");
  assert.equal(leaders({ kind: "card", status: "live", field: [{ name: "A vs B" }, { name: "C vs D" }] }), "A vs B");
});

test("the state below the time", () => {
  const e = { kind: "match", sport: "soccer", start: Date.now(), tbd: null, clock: "" };
  assert.equal(when({ ...e, status: "live" }).low, "Live");
  assert.equal(when({ ...e, status: "finished" }).low, "Finished");
  assert.equal(when({ ...e, status: "live", clock: "23'" }).live, true);
  assert.equal(when({ ...e, status: "live", sport: "golf", paused: true }).live, false);
});

test("a followed event, by league, team or player", () => {
  const e = { league: "l", home: { id: "h" }, away: { id: "a" }, field: [{ id: "p" }] };
  for (const id of ["l", "h", "a", "p"]) assert.ok(isFollowed(e, new Set([id])), id);
  assert.ok(!isFollowed({ ...e, home: null, away: null }, new Set(["h"])));
});

test("a tee time is a clock time, and other texts stay", () => {
  assert.equal(entryDetail({ detail: "Thru 7" }), "Thru 7");
  assert.match(entryDetail({ detail: "2026-11-28T23:05Z" }), /^\d{1,2}:\d\d/);
});

test("there is one switch for each type of notification", () => {
  assert.deepEqual(SETTINGS.map((s) => s[0]), ["reminder", "start", "score", "period", "red_card", "leader", "end", "change", "qualifying", "practice"]);
});

test("the favorites follow the start only: an event that runs or ended keeps its place", () => {
  const leagues = [{ id: "a", rank: 0 }, { id: "b", rank: 1 }];
  const e = (id, league, start, status) => ({ id, league, start, status });
  const list = [e("3", "a", 30, "scheduled"), e("2b", "b", 20, "live"), e("1", "a", 10, "finished"), e("2a", "a", 20, "scheduled")];
  const ids = (l) => byStart(l, leagues).map(([league, x]) => [league, x.map((y) => y.id)]);
  assert.deepEqual(ids(list), [["a", ["1", "2a"]], ["b", ["2b"]], ["a", ["3"]]]);
  assert.deepEqual(ids(list.map((x) => ({ ...x, status: "finished" }))), ids(list));
});

test("the bell of one event is an exception to the bells of its teams and league", () => {
  const e = { id: "e", kind: "match", league: "l", home: { id: "h" }, away: { id: "a" }, field: [] };
  const team = (notify) => ({ kind: "team", id: "h", notify });
  const own = (notify) => ({ kind: "event", id: "e", notify });
  assert.equal(notifies(e, [team(true)], {}), true);
  assert.equal(notifies(e, [team(false)], {}), false);
  assert.equal(notifies(e, [team(false), { kind: "league", id: "l", notify: true }], {}), true);
  assert.equal(notifies(e, [team(true), own(false)], {}), false);
  assert.equal(notifies({ ...e, kind: "practice" }, [team(true)], { practice: false }), false);
  assert.equal(notifies({ ...e, kind: "practice" }, [team(true), own(true)], { practice: false }), true);
  // Off, and then back to the usual state without an entry
  assert.deepEqual(bellChange(e, [team(true)], {}), { kind: "event", id: "e", notify: false, on: true });
  assert.deepEqual(bellChange(e, [team(true), own(false)], {}), { kind: "event", id: "e", notify: true, on: false });
});

test("the loser is gray, and both sides after a draw", () => {
  const gray = (status, a, b) => [isGray({ status }, a, b), isGray({ status }, b, a)];
  const side = (score, winner = false) => ({ score, winner });
  assert.deepEqual(gray("finished", side("2", true), side("1")), [false, true]);
  assert.deepEqual(gray("finished", side("1"), side("1")), [true, true]);
  assert.deepEqual(gray("finished", side("1", true), side("1")), [false, true]); // after penalties
  assert.deepEqual(gray("finished", side(""), side("")), [false, false]); // no result yet
  assert.deepEqual(gray("live", side("1"), side("1")), [false, false]);
});
