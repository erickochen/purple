// Key rules of the landing page demo, checked against the real bundle.
const test = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");

const root = join(__dirname, "..", "..");
const demoJs = require(join(root, "site", "demo.js"));
const bundle = JSON.parse(
  readFileSync(join(root, "assets", "demo", "demo.json"), "utf8"),
);
const PAGE_COUNT = 6;
const IN_VIEW = { paused: false, ratio: 1, focusTag: "BODY" };

test("a frame has one group per terminal row", () => {
  const markup = demoJs.frameMarkup(bundle, bundle.pages[0].states[0].rows);
  assert.equal(markup.split("<g transform=").length - 1, bundle.rows);
  assert.ok(markup.startsWith('<g transform="translate(14,14)">'));
});

test("every row points at elements that exist", () => {
  assert.equal(bundle.version, 2);
  for (const row of bundle.rows_table) {
    for (const id of row) assert.equal(typeof bundle.elements[id], "string");
  }
  assert.equal(new Set(bundle.elements).size, bundle.elements.length);
});

test("every key target in the bundle exists", () => {
  for (const page of bundle.pages) {
    assert.equal(page.jump.length, bundle.rows, page.name);
    assert.equal(page.help.length, bundle.rows, page.name);
    for (const state of page.states) {
      for (const key of ["j", "k", "v"]) {
        assert.ok(page.states[state[key]], `${page.name} ${key}`);
      }
    }
  }
});

test("Tab walks all pages and returns to the first", () => {
  const demo = demoJs.createDemo(bundle);
  for (let i = 1; i <= PAGE_COUNT; i++) {
    const result = demo.press("Tab", false);
    assert.deepEqual(result, { hint: "Tab", caption: null, taken: true });
    assert.equal(demo.view().page, i % PAGE_COUNT);
  }
});

test("Shift+Tab goes to the last page", () => {
  const demo = demoJs.createDemo(bundle);
  demo.press("Tab", true);
  assert.equal(demo.view().page, PAGE_COUNT - 1);
});

test("a number key goes to the page at that place", () => {
  const demo = demoJs.createDemo(bundle);
  for (const place of [3, 1, PAGE_COUNT]) {
    const result = demo.press(String(place), false);
    assert.deepEqual(result, { hint: null, caption: null, taken: true });
    assert.equal(demo.view().page, place - 1);
  }
  demo.press("?", false);
  demo.press("2", false);
  assert.deepEqual(
    { page: demo.view().page, overlay: demo.view().overlay },
    { page: 1, overlay: null },
  );
});

test("a number past the last page and zero change nothing", () => {
  const demo = demoJs.createDemo(bundle);
  demo.press("2", false);
  const past = demo.press(String(PAGE_COUNT + 1), false);
  assert.deepEqual(past, { hint: null, caption: null, taken: false });
  assert.equal(demo.view().page, 1);
  assert.equal(demo.press("0", false).caption, "other");
  assert.equal(demo.view().page, 1);
});

test("j, k and v follow the bundle", () => {
  const demo = demoJs.createDemo(bundle);
  const start = bundle.pages[0].states[0];
  demo.press("j", false);
  assert.deepEqual(demo.view().rows, bundle.pages[0].states[start.j].rows);
  demo.press("k", false);
  assert.deepEqual(demo.view().rows, start.rows);
  demo.press("v", false);
  assert.deepEqual(demo.view().rows, bundle.pages[0].states[start.v].rows);
});

test("arrow keys move like j and k and are taken from the page", () => {
  const demo = demoJs.createDemo(bundle);
  const start = bundle.pages[0].states[0];
  assert.equal(demo.press("ArrowDown", false).taken, true);
  assert.deepEqual(demo.view().rows, bundle.pages[0].states[start.j].rows);
  assert.equal(demo.press("ArrowUp", false).hint, "k");
});

test("a page keeps its own state across Tab", () => {
  const demo = demoJs.createDemo(bundle);
  demo.press("j", false);
  const moved = demo.view().rows;
  for (let i = 0; i < PAGE_COUNT; i++) demo.press("Tab", false);
  assert.deepEqual(demo.view().rows, moved);
});

test("colon and question mark open an overlay that Esc closes", () => {
  const demo = demoJs.createDemo(bundle);
  assert.equal(demo.press(":", true).hint, ":");
  assert.deepEqual(demo.view().rows, bundle.pages[0].jump);
  assert.equal(demo.view().caption, "jump");
  assert.deepEqual(demo.view().regions, []);
  demo.press("Escape", false);
  assert.equal(demo.view().overlay, null);
  assert.equal(demo.view().paused, false);
  demo.press("?", true);
  assert.deepEqual(demo.view().rows, bundle.pages[0].help);
});

test("j does not move the list behind an overlay", () => {
  const demo = demoJs.createDemo(bundle);
  demo.press("?", true);
  demo.press("j", false);
  demo.press("Escape", false);
  assert.deepEqual(demo.view().rows, bundle.pages[0].states[0].rows);
});

test("Esc with no overlay pauses until resume", () => {
  const demo = demoJs.createDemo(bundle);
  demo.press("Escape", false);
  assert.equal(demo.view().paused, true);
  assert.equal(demoJs.listens({ ...IN_VIEW, paused: true }), false);
  demo.resume();
  assert.equal(demo.view().paused, false);
});

test("Enter and other printable keys change nothing and say so", () => {
  const demo = demoJs.createDemo(bundle);
  const before = demo.view().rows;
  for (const key of ["Enter", "x", "/"]) {
    const result = demo.press(key, false);
    assert.deepEqual(result, { hint: null, caption: "other", taken: false });
  }
  assert.deepEqual(demo.view().rows, before);
  assert.equal(demo.press("F5", false).caption, null);
});

test("the demo listens only in view, unfocused and without a modifier", () => {
  assert.equal(demoJs.listens(IN_VIEW), true);
  assert.equal(demoJs.listens({ ...IN_VIEW, ratio: 0.49 }), false);
  assert.equal(demoJs.listens({ ...IN_VIEW, ratio: 0.5 }), true);
  for (const focusTag of ["A", "BUTTON", "INPUT", "TEXTAREA", "SELECT"]) {
    assert.equal(demoJs.listens({ ...IN_VIEW, focusTag }), false, focusTag);
  }
  for (const modifier of ["meta", "ctrl", "alt"]) {
    assert.equal(demoJs.listens({ ...IN_VIEW, [modifier]: true }), false);
  }
});

test("select jumps to a page and closes an overlay", () => {
  const demo = demoJs.createDemo(bundle);
  demo.press("?", true);
  demo.select(3);
  assert.equal(demo.view().page, 3);
  assert.equal(demo.view().overlay, null);
  assert.equal(demo.view().caption, "3");
});

const HOST_KEYS = { i: "i", T: "t", C: "c" };

test("overlay frames exist on the hosts page only", () => {
  bundle.pages.forEach((page, index) => {
    let open = 0;
    for (const state of page.states) {
      for (const field of Object.values(HOST_KEYS)) {
        if (state[field] === null) continue;
        assert.equal(state[field].length, bundle.rows, `${page.name} ${field}`);
        open++;
      }
    }
    assert.equal(open > 0, index === 0, page.name);
  });
});

test("i, T and C open an overlay on a host that Esc closes", () => {
  for (const [key, field] of Object.entries(HOST_KEYS)) {
    const demo = demoJs.createDemo(bundle);
    const start = bundle.pages[0].states[0];
    const result = demo.press(key, key !== "i");
    assert.deepEqual(result, { hint: key, caption: null, taken: false });
    assert.deepEqual(demo.view().rows, start[field]);
    assert.equal(demo.view().caption, field);
    assert.deepEqual(demo.view().regions, []);
    demo.press("j", false);
    demo.press("Escape", false);
    assert.equal(demo.view().paused, false);
    assert.deepEqual(demo.view().rows, start.rows);
  }
});

test("a key without an overlay changes nothing and says nothing", () => {
  const demo = demoJs.createDemo(bundle);
  demo.press("Tab", false);
  const before = demo.view().rows;
  for (const key of Object.keys(HOST_KEYS)) {
    const result = demo.press(key, false);
    assert.deepEqual(result, { hint: null, caption: null, taken: false });
  }
  assert.deepEqual(demo.view().rows, before);
  assert.equal(demo.view().overlay, null);
});

test("Tab closes a host overlay and moves on", () => {
  const demo = demoJs.createDemo(bundle);
  demo.press("i", false);
  assert.equal(demo.view().overlay, "i");
  demo.press("Tab", false);
  assert.equal(demo.view().overlay, null);
  assert.equal(demo.view().page, 1);
});

test("an open host overlay does not switch to another one", () => {
  const demo = demoJs.createDemo(bundle);
  demo.press("i", false);
  const result = demo.press("T", true);
  assert.equal(result.hint, null);
  assert.equal(demo.view().overlay, "i");
  assert.deepEqual(demo.view().rows, bundle.pages[0].states[0].i);
});

test("the self-running start shows a detail overlay and ends at rest", () => {
  const demo = demoJs.createDemo(bundle);
  let shown = 0;
  for (const key of demoJs.SELF_KEYS) {
    demo.press(key, false);
    assert.equal(demo.view().paused, false, `paused after ${key}`);
    if (demo.view().overlay === "i") shown++;
  }
  assert.ok(shown > 0);
  assert.equal(demo.view().page, 0);
  assert.equal(demo.view().overlay, null);
});

test("the tab bar holds every page name, left to right", () => {
  const spans = demoJs.tabSpans(bundle);
  assert.deepEqual(spans.map((s) => s.page), [0, 1, 2, 3, 4, 5]);
  for (let i = 1; i < spans.length; i++) {
    assert.ok(spans[i].x > spans[i - 1].x + spans[i - 1].w);
  }
});
