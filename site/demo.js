// The interactive terminal on the landing page. The first half is logic that
// also runs under Node. boot() at the end wires it to the page.
(function (root) {
  "use strict";

  // Keys count once half of the terminal is in view.
  var VISIBLE_RATIO = 0.5;
  // The tab bar is the box in the top three rows of every frame.
  var TAB_BAR_ROWS = 3;
  // A pressed key stays purple this long, then fades through the CSS rule.
  var KEY_FLASH_MS = 160;
  // Longer for a key the demo presses by itself, so the eye can find it.
  var SELF_FLASH_MS = 520;
  // One self-pressed key per interval.
  var SELF_INTERVAL_MS = 1500;
  // Per letter of the typed command.
  var TYPE_INTERVAL_MS = 75;
  // Pause between the typed command and the first row.
  var PAINT_DELAY_MS = 320;
  // Per row while the first frame paints.
  var ROW_PAINT_MS = 14;
  // Rows in the first frame, which paints before the data arrives.
  var FIRST_FRAME_ROWS = 36;
  // How long the install button reads "Copied".
  var COPIED_MS = 1600;
  var COMMAND = "purple";
  var INSTALL = "curl -fsSL getpurple.sh | sh";
  var SELF_KEYS = ["j", "j", "j", "i", "Escape", "v", "v", "k", "k", "Tab",
    "j", "j", "Tab", "Tab", "Tab", "Tab", "Tab"];
  var FOCUS_TAGS = /^(A|BUTTON|INPUT|TEXTAREA|SELECT)$/;
  var OVERLAYS = { ":": "jump", "?": "help" };
  // Keys that open an overlay on the selected host, each mapped to the state
  // field that holds its frame.
  var HOST_OVERLAYS = { i: "i", T: "t", C: "c" };
  var TAB_TEXT = /<text x="(\d+)"[^>]*textLength="(\d+)"[^>]*>([^<]+)<\/text>/g;

  function rowMarkup(bundle, row) {
    var ids = bundle.rows_table[row];
    var out = "";
    for (var i = 0; i < ids.length; i++) out += bundle.elements[ids[i]];
    return out;
  }

  function frameMarkup(bundle, rows) {
    var out = "";
    for (var i = 0; i < rows.length; i++) {
      var top = bundle.pad + i * bundle.cell_h;
      out += '<g transform="translate(' + bundle.pad + "," + top + ')">';
      out += rowMarkup(bundle, rows[i]) + "</g>";
    }
    return out;
  }

  function tabSpans(bundle) {
    var names = bundle.pages.map(function (p) { return p.name; });
    var rows = bundle.pages[0].states[0].rows;
    var spans = [];
    for (var row = 0; row < TAB_BAR_ROWS; row++) {
      var source = rowMarkup(bundle, rows[row]);
      var match;
      TAB_TEXT.lastIndex = 0;
      while ((match = TAB_TEXT.exec(source))) {
        var page = names.indexOf(match[3]);
        if (page !== -1) {
          spans.push({ page: page, row: row, x: +match[1], w: +match[2] });
        }
      }
    }
    return spans;
  }

  function listens(ctx) {
    if (ctx.paused || ctx.ratio < VISIBLE_RATIO) return false;
    if (FOCUS_TAGS.test(ctx.focusTag || "")) return false;
    return !ctx.meta && !ctx.ctrl && !ctx.alt;
  }

  function createDemo(bundle) {
    var count = bundle.pages.length;
    var page = 0;
    var overlay = null;
    var paused = false;
    var at = bundle.pages.map(function () { return 0; });

    function state() { return bundle.pages[page].states[at[page]]; }

    function overlayRows() {
      return bundle.pages[page][overlay] || state()[overlay];
    }

    function view() {
      return {
        page: page,
        overlay: overlay,
        paused: paused,
        rows: overlay ? overlayRows() : state().rows,
        regions: overlay ? [] : state().regions,
        caption: overlay || String(page),
      };
    }

    function move(key) { if (!overlay) at[page] = state()[key]; }

    function press(key, shift) {
      var result = { hint: null, caption: null, taken: false };
      if (key === "Tab") {
        overlay = null;
        page = (page + (shift ? count - 1 : 1)) % count;
        result.hint = "Tab";
        result.taken = true;
      } else if (key.length === 1 && key >= "1" && key <= "9") {
        // A number goes to the page at that place. Past the last page it
        // does nothing.
        if (+key <= count) {
          overlay = null;
          page = +key - 1;
          result.taken = true;
        }
      } else if (key === "Escape") {
        if (overlay) overlay = null; else paused = true;
      } else if (OVERLAYS[key]) {
        overlay = OVERLAYS[key];
        result.hint = key;
      } else if (HOST_OVERLAYS[key]) {
        if (!overlay && state()[HOST_OVERLAYS[key]]) {
          overlay = HOST_OVERLAYS[key];
          result.hint = key;
        }
      } else if (key === "j" || key === "ArrowDown") {
        move("j");
        result.hint = "j";
        result.taken = true;
      } else if (key === "k" || key === "ArrowUp") {
        move("k");
        result.hint = "k";
        result.taken = true;
      } else if (key === "v") {
        move("v");
        result.hint = "v";
      } else if (key.length === 1 || key === "Enter") {
        result.caption = "other";
      }
      return result;
    }

    function select(index) { overlay = null; page = index; }
    function resume() { paused = false; }

    return { view: view, press: press, select: select, resume: resume };
  }

  function boot() {
    var doc = root.document;
    function byId(id) { return doc.getElementById(id); }

    var copyButton = byId("copy");
    if (copyButton) {
      copyButton.addEventListener("click", function () {
        var label = byId("copyk");
        var clipboard = root.navigator.clipboard;
        if (!clipboard) return;
        clipboard.writeText(INSTALL).then(function () {
          label.textContent = "Copied";
          copyButton.classList.add("done");
          root.setTimeout(function () {
            label.textContent = "Copy";
            copyButton.classList.remove("done");
          }, COPIED_MS);
        }, function () {});
      });
    }
    // A button clicked with the pointer gives focus back, so it does not hold
    // the keys. A click from the keyboard has no detail and keeps its focus.
    doc.addEventListener("click", function (e) {
      var button = e.target.closest && e.target.closest("button");
      if (button && e.detail) button.blur();
    });

    var wrap = byId("demo");
    if (!wrap) return;
    var box = byId("shot");
    var svg = byId("frame");
    var hots = byId("hots");
    var tryLine = byId("try");
    var tryMsg = byId("trymsg");
    var prompt = byId("prompt");
    var typed = byId("typed");
    var tabs = byId("tabs");
    var dims = [byId("d0"), byId("d1"), byId("d2"), byId("d3")];
    var caps = wrap.querySelectorAll("[data-cap]");
    var liveText = tryMsg.textContent;
    var pausedText = tryLine.getAttribute("data-paused");
    var still = root.matchMedia("(prefers-reduced-motion: reduce)").matches;

    var bundle = null;
    var demo = null;
    var spans = [];
    var width = 0;
    var height = 0;
    var ratio = 1;
    var painted = false;
    var touched = false;
    var selfTimer = null;
    var selfStep = 0;

    function place(el, x, y, w, h) {
      el.style.left = (x / width * 100) + "%";
      el.style.top = (y / height * 100) + "%";
      el.style.width = (w / width * 100) + "%";
      el.style.height = (h / height * 100) + "%";
    }
    function light(x, y, w, h) {
      place(dims[0], 0, 0, width, y);
      place(dims[1], 0, y + h, width, height - y - h);
      place(dims[2], 0, y, x, h);
      place(dims[3], x + w, y, width - x - w, h);
      box.classList.add("lit");
    }
    function dark() { box.classList.remove("lit"); }
    function hot(className) {
      var el = doc.createElement("div");
      el.className = className;
      hots.appendChild(el);
      return el;
    }
    function showCaption(name) {
      for (var i = 0; i < caps.length; i++) {
        caps[i].hidden = caps[i].getAttribute("data-cap") !== name;
      }
    }

    function draw(note) {
      var view = demo.view();
      var pad = bundle.pad;
      var cw = bundle.cell_w;
      var ch = bundle.cell_h;
      dark();
      hots.textContent = "";
      svg.innerHTML = frameMarkup(bundle, view.rows);
      showCaption(note || view.caption);
      // Larger boxes first, so a box inside another stays reachable.
      var regions = view.regions.slice().sort(function (a, b) {
        return b.w * b.h - a.w * a.h;
      });
      regions.forEach(function (r) {
        var x = pad + r.x * cw;
        var y = pad + r.y * ch;
        var el = hot("hot");
        el.style.cursor = "default";
        place(el, x, y, r.w * cw, r.h * ch);
        el.onmouseenter = function () { light(x, y, r.w * cw, r.h * ch); };
        el.onmouseleave = dark;
      });
      // One row of slack above and below makes a page name easy to hit.
      spans.forEach(function (s) {
        var el = hot("hot tab");
        place(el, pad + s.x - cw, pad + (s.row - 0.5) * ch, s.w + 2 * cw, 2 * ch);
        el.onclick = function () { stopSelf(); demo.select(s.page); draw(); };
      });
      var buttons = tabs.querySelectorAll("button");
      for (var i = 0; i < buttons.length; i++) {
        buttons[i].setAttribute("aria-current", String(i === view.page));
      }
    }

    function flash(key, hold) {
      var el = byId("k-" + key);
      if (!el) return;
      el.className = "hit";
      root.setTimeout(function () { el.className = ""; }, hold);
    }
    function setPaused(on) {
      tryLine.classList.toggle("off", on);
      tryMsg.textContent = on ? pausedText : liveText;
    }
    function act(key, shift, hold) {
      var result = demo.press(key, shift);
      if (result.hint) flash(result.hint, hold);
      if (demo.view().paused) setPaused(true);
      draw(result.caption);
      return result.taken;
    }

    function stopSelf() {
      touched = true;
      if (selfTimer) { root.clearInterval(selfTimer); selfTimer = null; }
    }
    function startSelf() {
      if (touched || selfTimer || still || !demo || !painted) return;
      selfTimer = root.setInterval(function () {
        if (demo.view().paused) { stopSelf(); return; }
        if (ratio < VISIBLE_RATIO || doc.hidden) return;
        act(SELF_KEYS[selfStep], false, SELF_FLASH_MS);
        selfStep++;
        // One pass ends back on the first page.
        if (selfStep === SELF_KEYS.length) stopSelf();
      }, SELF_INTERVAL_MS);
    }

    doc.addEventListener("keydown", function (e) {
      if (!demo || !painted) return;
      var focus = doc.activeElement;
      var ctx = {
        paused: demo.view().paused,
        ratio: ratio,
        focusTag: focus && focus.tagName,
        meta: e.metaKey,
        ctrl: e.ctrlKey,
        alt: e.altKey,
      };
      if (!listens(ctx)) return;
      stopSelf();
      if (act(e.key, e.shiftKey, KEY_FLASH_MS)) e.preventDefault();
    });
    box.addEventListener("pointermove", stopSelf);
    box.addEventListener("pointerdown", function () {
      stopSelf();
      // No redraw here: the frame is unchanged and a redraw would remove the
      // page name under the pointer before its click arrives.
      if (demo && demo.view().paused) {
        demo.resume();
        setPaused(false);
      }
    });
    tabs.addEventListener("click", function (e) {
      var page = e.target.getAttribute && e.target.getAttribute("data-page");
      if (page === null || !demo || !painted) return;
      stopSelf();
      if (demo.view().paused) { demo.resume(); setPaused(false); }
      demo.select(+page);
      draw();
    });
    if (root.IntersectionObserver) {
      new root.IntersectionObserver(function (entries) {
        ratio = entries[entries.length - 1].intersectionRatio;
      }, { threshold: [0, VISIBLE_RATIO, 1] }).observe(box);
    }

    function ready() {
      painted = true;
      hots.style.display = "block";
      if (demo) { draw(); startSelf(); }
    }
    function launch() {
      var count = 0;
      svg.style.visibility = "hidden";
      hots.style.display = "none";
      prompt.style.display = "block";
      var typing = root.setInterval(function () {
        typed.textContent = COMMAND.slice(0, ++count);
        if (count < COMMAND.length) return;
        root.clearInterval(typing);
        root.setTimeout(function () {
          var row = 0;
          prompt.style.display = "none";
          svg.style.clipPath = "inset(0 0 100% 0)";
          svg.style.visibility = "visible";
          var paint = root.setInterval(function () {
            row++;
            var left = 100 - row * 100 / FIRST_FRAME_ROWS;
            svg.style.clipPath = "inset(0 0 " + left + "% 0)";
            if (row < FIRST_FRAME_ROWS) return;
            root.clearInterval(paint);
            svg.style.clipPath = "none";
            ready();
          }, ROW_PAINT_MS);
        }, PAINT_DELAY_MS);
      }, TYPE_INTERVAL_MS);
    }

    if (still) ready(); else launch();

    root.fetch(wrap.getAttribute("data-src"))
      .then(function (response) {
        if (!response.ok) throw new Error("demo data: " + response.status);
        return response.json();
      })
      .then(function (data) {
        // Data of another shape throws here, before anything is kept.
        var next = createDemo(data);
        var nextSpans = tabSpans(data);
        frameMarkup(data, next.view().rows);
        bundle = data;
        demo = next;
        spans = nextSpans;
        width = data.cols * data.cell_w + 2 * data.pad;
        height = data.rows * data.cell_h + 2 * data.pad;
        tryLine.classList.remove("wait");
        tabs.hidden = false;
        if (painted) { draw(); startSelf(); }
      })
      .catch(function () {
        // Without the data the first frame stays as a still image.
      });
  }

  var api = {
    rowMarkup: rowMarkup,
    frameMarkup: frameMarkup,
    tabSpans: tabSpans,
    listens: listens,
    createDemo: createDemo,
    SELF_KEYS: SELF_KEYS,
  };
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else if (root.document) {
    boot();
  }
})(typeof window === "undefined" ? globalThis : window);
