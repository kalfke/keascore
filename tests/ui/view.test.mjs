// node tests/ui/view.test.mjs
import assert from "node:assert/strict";
import test from "node:test";
import { addDays, byLeague, isoDate, label, shares, startOf, when } from "../../static/view.js";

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
