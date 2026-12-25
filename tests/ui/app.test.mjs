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

const page = Object.fromEntries(["main", "tabs", "nav", "bell", "apk", "search"].map((id) => [id, new Node(id)]));
const now = Date.now();
const side = (id, name) => ({ id, name, logo: "", score: "", periods: [], winner: false });
const match = (id, status, start) => ({
  id, status, start, league: "l", sport: "soccer", kind: "match", clock: "", tbd: null, name: "", group: "", venue: "", field: [],
  home: side("h", "Home"), away: side("a", "Away"),
});
let me, sent, fail;
const answers = {
  leagues: () => ({ sports: [{ id: "soccer", name: "Soccer" }], leagues: [{ id: "l", name: "League", sport: "soccer", country: "", rank: 1 }] }),
  me: () => me,
  sync: () => ({ events: [match("next", "scheduled", now + 36e5), match("past", "finished", now - 864e5)] }),
  league: () => ({ events: [], tables: [] }),
};

Object.assign(globalThis, {
  Node,
  document: {
    hidden: false, getElementById: (id) => page[id] ?? page.main.all().find((n) => n.attributes.id === id) ?? null,
    createElement: (t) => new Node(t), createElementNS: (_, t) => new Node(t), addEventListener() {},
  },
  location: { hash: "#/favorites" }, matchMedia: () => ({ matches: false }), addEventListener() {}, scrollTo() {},
  setInterval() {},
  fetch: async (url, options) => {
    const path = url.replace("/api/v1/", "").split("?")[0];
    const reply = (status, body) => ({ ok: status === 200, status, json: async () => body });
    if (!options) return answers[path] ? reply(200, answers[path]()) : reply(404, {});
    const body = JSON.parse(options.body);
    sent.push(body);
    if (fail) return reply(500, { error: "No space left" });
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
const tab = async (n) => { page.tabs.children[n].listeners.click(); await settle(); };

test("each coming match of the favorites has a bell, and a finished one has none", async () => {
  const label = "Notifications for Home - Away";
  assert.equal(page.main.all().filter((n) => n.attributes["aria-label"] === label).length, 1);
  assert.equal(pressed(label), "true");
  assert.deepEqual(await click(label), { kind: "event", id: "next", notify: false, on: true });
  assert.equal(pressed(label), "false");
  assert.deepEqual(await click(label), { kind: "event", id: "next", notify: true, on: false });
  assert.equal(pressed(label), "true");
});

test("the bell and the star of a team are separate", async () => {
  await tab(1);
  const bell = "Notifications for Home";
  const off = await click(bell);
  assert.deepEqual([off.id, off.on, off.notify], ["h", true, false]);
  assert.equal(pressed(bell), "false");
  assert.equal(pressed("Unfollow Home"), "true", "still a favorite");
  await tab(0);
  assert.equal(pressed("Notifications for Home - Away"), "false", "its matches are silent too");
  await tab(1);
  assert.equal((await click("Unfollow Home")).on, false);
  assert.equal(page.main.find(bell), undefined, "no bell without the star");
});

test("a new favorite competition starts with its bell on", async () => {
  location.hash = "#/leagues";
  await tab(0);
  assert.equal(page.main.find("Notifications for League"), undefined);
  location.hash = "#/leagues";
  await click("Follow League");
  assert.equal(pressed("Notifications for League"), "true");
});

test("an error of the server is on the page, and the bell stays", async () => {
  fail = true;
  await click("Notifications for League");
  await click("Unfollow League");
  fail = false;
  assert.match(page.main.text, /No space left/);
  assert.equal(pressed("Notifications for League"), "true");
});

test("no download button without a published app", () => {
  assert.notEqual(page.apk.hidden, false);
});
