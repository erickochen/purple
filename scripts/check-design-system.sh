#!/usr/bin/env bash
# Design system enforcement checks.
# Run after cargo doc and before smoke_tui in the pre-commit sequence.

set -euo pipefail

# 1. No manual Block construction outside design.rs/mod.rs.
#    Catches the chain whether `.borders(` lands on the same line or wraps
#    after rustfmt splits the call. Earlier single-line grep missed
#    `Block::default()` followed by `.borders(...)` on the next line
#    (verified false-negative in jump.rs:121 before the 3.15.0 sweep).
BLOCK_HITS=$(grep -rnE 'Block::(default|new|bordered)\s*\(\s*\)' src/ui/ --include='*.rs' \
    | grep -v 'design\.rs' | grep -v 'mod\.rs' | grep -v '_tests\.rs' \
    || true)
if [ -n "$BLOCK_HITS" ]; then
    echo "ERROR: Manual Block construction found outside allowed files."
    echo "       Use design::overlay_block() / overlay_block_line() / plain_overlay_block() /"
    echo "       danger_block() / danger_block_line() / main_block() / main_block_line() /"
    echo "       search_block() / search_block_line() / search_overlay_block_line()."
    echo "$BLOCK_HITS"
    exit 1
fi

# 2. No direct footer builders (footer_action / footer_key_span) called from screens.
#    Inline `theme::footer_key()` styling inside content (e.g. welcome "Press ? for help"
#    or the host-list compound title's tag labels) is allowed — those are content spans,
#    not footer actions. Footer actions must flow through the `design::Footer` builder.
if grep -rn 'super::footer_action\|super::footer_key_span' src/ui/ \
    --include='*.rs' | grep -v 'design\.rs' | grep -v 'mod\.rs' \
    | grep -q .; then
    echo "ERROR: Manual footer construction found. Use design::Footer builder."
    grep -rn 'super::footer_action\|super::footer_key_span' src/ui/ \
        --include='*.rs' | grep -v 'design\.rs' | grep -v 'mod\.rs'
    exit 1
fi

# 3. No old notification API outside method definitions and delegations.
#
# Exclusions:
#  - `src/app/status_state.rs` is the defining module, so its own inline
#    `#[cfg(test)] mod tests` may call its deprecated `set_*` methods to
#    verify their behaviour. The deprecation is already signalled by the
#    `#[deprecated]` attribute on the definition site.
#  - `src/app.rs` dispatches through `status_center.set_*` shims; the
#    regex is anchored to that file so the exception cannot leak.
if grep -rn 'set_status\|set_background_status\|set_sticky_status\|set_info_status' \
    src/ --include='*.rs' \
    | grep -v 'tests\.rs' | grep -v 'test_' | grep -v '#\[deprecated' \
    | grep -v 'pub fn ' | grep -v 'pub use ' \
    | grep -v 'self\.set_' | grep -Ev '^src/app\.rs:[0-9]+:.*status_center\.set_' \
    | grep -v '^src/app/status_state\.rs:' \
    | grep -v '// ' | grep -v '/// ' \
    | grep -q .; then
    echo "ERROR: Old notification API used. Use app.notify/notify_error/etc."
    grep -rn 'set_status\|set_background_status\|set_sticky_status\|set_info_status' \
        src/ --include='*.rs' \
        | grep -v 'tests\.rs' | grep -v 'test_' | grep -v '#\[deprecated' \
        | grep -v 'pub fn ' | grep -v 'pub use ' \
        | grep -v 'self\.set_' | grep -Ev '^src/app\.rs:[0-9]+:.*status_center\.set_' \
        | grep -v '^src/app/status_state\.rs:' \
        | grep -v '// ' | grep -v '/// '
    exit 1
fi

# 4. No direct centered_rect calls from screen files.
if grep -rn 'centered_rect(' src/ui/ --include='*.rs' \
    | grep -v 'design\.rs' | grep -v 'mod\.rs' | grep -q .; then
    echo "ERROR: Direct centered_rect() call found. Use design::overlay_area()."
    grep -rn 'centered_rect(' src/ui/ --include='*.rs' \
        | grep -v 'design\.rs' | grep -v 'mod\.rs'
    exit 1
fi

# 5. No hardcoded highlight_symbol outside design.rs/mod.rs
if grep -rn 'highlight_symbol("' src/ui/ --include='*.rs' \
    | grep -v 'design\.rs' | grep -v 'mod\.rs' | grep -q .; then
    echo "ERROR: Hardcoded highlight_symbol found. Use design::LIST_HIGHLIGHT or design::HOST_HIGHLIGHT."
    grep -rn 'highlight_symbol("' src/ui/ --include='*.rs' \
        | grep -v 'design\.rs' | grep -v 'mod\.rs'
    exit 1
fi

# 6. No local padded() closures in screen files (use design::padded_usize).
if grep -rEn 'w \+ w / 10' src/ui/ --include='*.rs' \
    | grep -v 'design\.rs' | grep -v 'mod\.rs' | grep -q .; then
    echo "ERROR: Local padded() closure found. Use design::padded_usize()."
    grep -rEn 'w \+ w / 10' src/ui/ --include='*.rs' \
        | grep -v 'design\.rs' | grep -v 'mod\.rs'
    exit 1
fi

# 7. No local render_divider wrappers in screen files (call super::render_divider directly).
if grep -rEn '^fn render_divider\(' src/ui/ --include='*.rs' \
    | grep -v 'mod\.rs' | grep -q .; then
    echo "ERROR: Local render_divider() wrapper found. Call super::render_divider() directly."
    grep -rEn '^fn render_divider\(' src/ui/ --include='*.rs' \
        | grep -v 'mod\.rs'
    exit 1
fi

# 8. No inline icon / status / glyph codepoints outside design.rs.
#    Mirrors the full ICON_* / ROUTE_BRANCH / HOST_HIGHLIGHT / TREE_*
#    constant set exported by design.rs. Earlier release shipped 9
#    inline `\u{25CF}` / `\u{25CB}` / `\u{2716}` literals across 8 files
#    because this check only blocked `\u{25B8}` and `\u{2423}`. Keep
#    this regex in lockstep with the constants in design.rs.
INLINE_ICON_HITS=$(grep -rEn '"\\u\{(25B8|2423|25CF|25CB|25D0|25C9|25BE|2716|2713|26A0|258C|250A|25B2|00B7)\}"' \
    src/ui/ --include='*.rs' \
    | grep -v 'design\.rs' | grep -v '_tests\.rs' \
    | grep -v 'activity_chart\.rs' \
    || true)
if [ -n "$INLINE_ICON_HITS" ]; then
    echo "ERROR: Inline icon / status / chrome glyph codepoint found."
    echo "       Use design::ICON_ONLINE / ICON_STOPPED / ICON_PAUSED / ICON_ERROR /"
    echo "       ICON_SUCCESS / ICON_WARNING / ICON_SLOW / ICON_PENDING / ICON_TARGET /"
    echo "       ROUTE_BRANCH / TREE_BRANCH / TREE_EXPANDED / TREE_COLLAPSED /"
    echo "       HOST_HIGHLIGHT / PICKER_ARROW / TOGGLE_HINT."
    echo "$INLINE_ICON_HITS"
    exit 1
fi

# 8a. List rows render flush against LIST_HIGHLIGHT / HOST_HIGHLIGHT.
#     The first column of every row in a `List` widget is rendered straight
#     after the highlight_symbol. Rows that prepend extra whitespace via
#     `format!("   <name>", ...)` create a wider-than-elsewhere padded column
#     that drifts away from sibling overlays (see 2026-05-08 image #6 review).
#     Rule: no `format!("   ` (3+ leading spaces) inside src/ui except for
#     the explicit whitelist below — tree-glyph leaf indentation in
#     provider_list, and confirm-dialog body lines in file_browser.
LIST_PADDING_HITS=$(grep -rnE 'format!\("   ' src/ui/ --include='*.rs' \
    | grep -v '_tests\.rs' \
    | grep -v 'src/ui/provider_list\.rs:.*TREE_BRANCH' \
    | grep -v 'src/ui/file_browser\.rs:.*dest_path' \
    | grep -v 'src/ui/file_browser\.rs:.*more' \
    || true)
if [ -n "$LIST_PADDING_HITS" ]; then
    echo "ERROR: List-row content with 3+ leading spaces detected."
    echo "       Rows render directly after LIST_HIGHLIGHT / HOST_HIGHLIGHT;"
    echo "       extra spaces produce wider padding than other overlays."
    echo "       If this is a tree-aligned leaf row or confirm-dialog body,"
    echo "       extend the allowlist in scripts/check-design-system.sh."
    echo "$LIST_PADDING_HITS"
    exit 1
fi

# 8b. Footer key labels must come from messages::footer (single source of truth).
#     Detect: `.primary("...", " <word> ")` and `.action("...", " <word> ")` with
#     a string-literal label. The regex anchors on `, "` followed by content
#     ending in `")`. Allows passing in a variable (no quote on second arg).
#     Exempt: design.rs (the helpers themselves), the `messages/footer.rs` file,
#     and width-padding "compact"/" detail " labels in host_list which are
#     dynamic by view-state.
INLINE_FOOTER_HITS=$(grep -rnE '\.(primary|action)\("[^"]+",\s*"[^"]+"\)' src/ui/ --include='*.rs' \
    | grep -v 'design\.rs' \
    | grep -v 'messages' \
    | grep -v '_tests\.rs' \
    || true)
if [ -n "$INLINE_FOOTER_HITS" ]; then
    echo "ERROR: Inline footer label literal found. Use crate::messages::footer constants."
    echo "       Defined in src/messages/footer.rs."
    echo "$INLINE_FOOTER_HITS"
    exit 1
fi

# 9. Golden file count matches the number of visual_ test functions.
# Derived from the test source rather than a hardcoded constant, so adding a
# visual test no longer needs a manual bump. The invariant is 1:1 (each
# `fn visual_*` renders exactly one golden).
GOLDEN_COUNT=$(ls tests/visual_golden/*.golden 2>/dev/null | wc -l | tr -d ' ')
VISUAL_TEST_COUNT=$(grep -cE '^[[:space:]]*fn visual_' src/visual_regression_tests.rs | tr -d ' ')
if [ "$GOLDEN_COUNT" != "$VISUAL_TEST_COUNT" ]; then
    echo "ERROR: $VISUAL_TEST_COUNT visual_ test functions but $GOLDEN_COUNT golden files."
    echo "Each visual_ test must render exactly one golden. Run scripts/update-golden.sh."
    exit 1
fi

# 10. No content_and_footer / content_spacer_footer usage (use design::form_footer).
# These helpers were removed when all overlay footers unified to render below the block border.
if grep -rEn 'content_and_footer\(|content_spacer_footer\(' src/ui/ --include='*.rs' | grep -q .; then
    echo "ERROR: content_and_footer / content_spacer_footer were removed. Use design::form_footer for footer placement."
    grep -rEn 'content_and_footer\(|content_spacer_footer\(' src/ui/ --include='*.rs'
    exit 1
fi

# 11. No render_picker_overlay_wide usage (removed in favour of single uniform picker).
# All pickers must call render_picker_overlay so they share the same width range and
# height ceiling (design::PICKER_MIN_W..=PICKER_MAX_W and design::PICKER_MAX_H).
if grep -rEn 'render_picker_overlay_wide' src/ui/ --include='*.rs' | grep -q .; then
    echo "ERROR: render_picker_overlay_wide was removed. All pickers must use render_picker_overlay."
    grep -rEn 'render_picker_overlay_wide' src/ui/ --include='*.rs'
    exit 1
fi

# 12. Picker overlays must use picker_overlay_width(frame), not raw PICKER_MIN_W or
# overlay_area(70, ...) for width. This keeps every picker the same visual size.
if grep -rEn 'centered_rect_fixed\(design::PICKER_MIN_W,' src/ui/ --include='*.rs' \
    | grep -v 'design\.rs\|mod\.rs' | grep -q .; then
    echo "ERROR: Picker uses raw PICKER_MIN_W for width. Use super::picker_overlay_width(frame)."
    grep -rEn 'centered_rect_fixed\(design::PICKER_MIN_W,' src/ui/ --include='*.rs' \
        | grep -v 'design\.rs\|mod\.rs'
    exit 1
fi

# 13. No internal footer rendering to Layout chunks in overlay screens.
# Overlays must render footers via design::render_overlay_footer / form_footer,
# not via Layout::vertical footer rows. host_list.rs is the main screen (not an
# overlay) and is the only allowed exception.
if grep -rEn 'render_footer_with_status\(frame, (chunks|rows|inner_chunks)\[|render_with_status\(frame, (chunks|rows|inner_chunks)\[' \
    src/ui/ --include='*.rs' | grep -v 'host_list\.rs' | grep -v 'test' | grep -q .; then
    echo "ERROR: Footer rendered to Layout chunk instead of design::render_overlay_footer."
    grep -rEn 'render_footer_with_status\(frame, (chunks|rows|inner_chunks)\[|render_with_status\(frame, (chunks|rows|inner_chunks)\[' \
        src/ui/ --include='*.rs' | grep -v 'host_list\.rs' | grep -v 'test'
    exit 1
fi

# 14. theme::success() may not be used to colour live-state glyphs.
#
# Design system rule: `online_dot()` / `online_dot_pulsing()`
# encode "host or tunnel is live right now". `success()` encodes a
# positive action outcome (a check-mark, a toast, "saved successfully").
# Mixing them produces multiple shades of green for the same semantic
# tier and breaks the cross-screen rhythm.
#
# Files allowed to call `theme::success()` for action-outcome surfaces:
# - snippet_output.rs        — exit-code zero badge (one-shot outcome)
# - provider_list.rs         — sync-completion check icon (one-shot outcome)
# - bulk_tag_editor.rs       — tag-diff arrows (action outcome: "this tag was added")
# - detail_panel.rs          — vault-cert `Signed` state (one-shot outcome). Mixed file:
#                              live-state callers MUST use `online_dot()` (see lines
#                              above where `running` and `online` were migrated).
#                              When adding new green spans here, choose deliberately.
if grep -rEn 'theme::success\(\)' src/ui/ --include='*.rs' \
    | grep -v 'snippet_output\.rs' \
    | grep -v 'provider_list\.rs' \
    | grep -v 'bulk_tag_editor\.rs' \
    | grep -v 'detail_panel\.rs' \
    | grep -v 'design\.rs' \
    | grep -v 'mod\.rs' \
    | grep -v 'theme.*tests' \
    | grep -q .; then
    echo "ERROR: theme::success() used for what looks like a live-state indicator."
    echo "       Use theme::online_dot() or theme::online_dot_pulsing(spinner_tick)"
    echo "       for live-now signals. Reserve success() for action-outcome content"
    echo "       (toast banners, completion icons). Add an exception above if your"
    echo "       file is a new toast/outcome surface."
    grep -rEn 'theme::success\(\)' src/ui/ --include='*.rs' \
        | grep -v 'snippet_output\.rs' \
        | grep -v 'provider_list\.rs' \
        | grep -v 'bulk_tag_editor\.rs' \
        | grep -v 'detail_panel\.rs' \
        | grep -v 'design\.rs' \
        | grep -v 'mod\.rs' \
        | grep -v 'theme.*tests'
    exit 1
fi

# 15. Footer chip ordering — primary action first, exit (Esc/Ctrl+C) last.
#
# Canonical order purple already uses in 11+ overlays:
#   .primary("Enter", ...)        // first
#   .action(...)                  // navigation / mode / feature keys
#   .action("Esc"|"Ctrl+C", ...)  // last (exit)
#
# Two violations are flagged:
#  (a) `.action(...)` followed by `.primary(...)` — primary must come BEFORE
#      any action chip on the same builder.
#  (b) `.action("Esc"|"Ctrl+C", ...)` followed by another `.action(...)` —
#      exit chip must be the LAST action.
#
# A footer may be one chain or a variable that grows over several statements.
# Both are followed. Calls in branches that exclude each other (`if`/`else`,
# match arms) are not compared. An exit chip is known by its key or by an
# `ESC_*`/`CTRL_C_*` label, whatever path that label is written with.
#
# Files exempt: design.rs (the builder definition), tests files. The screens
# in LEAVE_KEY_FIRST open with the leave key by design. Extend that list only
# for a screen that follows the same pattern.
python3 - <<'PY' || exit 1
import re, sys, os

ROOT = "src/ui"
LEAVE_KEY_FIRST = {"src/ui/whats_new.rs", "src/ui/container_logs.rs"}
violations = []

# Comments, strings and char literals. Lifetimes do not match.
OPAQUE = re.compile(
    r'//[^\n]*|/\*.*?\*/|r(#*)".*?"\1|"(?:\\.|[^"\\])*"|' r"'(?:\\[^']+|[^\\'])'",
    re.DOTALL,
)
CALL = re.compile(r"\.\s*(primary|action)\s*\(")
RECEIVER = re.compile(r"((?:\w+::)*Footer::new\(\s*\)|\b\w+)\s*$")
TARGET = re.compile(r"(\blet\s+(?:mut\s+)?)?\b(\w+)\s*=\s*$")
# `f = Footer::new();` starts over, `g = f;` carries the calls of `f` along.
MOVED = re.compile(r"\b(\w+)\s*=\s*(?:(?:\w+::)*Footer::new\(\s*\)|(\w+))\s*;")
BRANCH_VALUE = re.compile(r"\b(\w+)\s*=\s*(?:if|match)\b[^;{}]*$")
EXIT_KEY = re.compile(r'"(?:[^"]*/)?(?:Esc|Ctrl\+C)(?:/[^"]*)?"')
EXIT_LABEL = re.compile(r"\b(?:ESC|CTRL_C)_[A-Z_]+\s*,?\s*$")


def blank(match):
    return re.sub(r"[^\n]", " ", match.group())


def pairs(code, opening, closing):
    """Position of each opening bracket mapped to its closing one."""
    found, stack = {}, []
    for at, ch in enumerate(code):
        if ch == opening:
            stack.append(at)
        elif ch == closing and stack:
            found[stack.pop()] = at
    return found


def other_arm(code, a, b):
    """True when `a` and `b` stand in different arms of one match."""
    depth = lowest = 0
    found = False
    for at in range(a, b):
        if code[at] in "({":
            depth += 1
        elif code[at] in ")}":
            depth -= 1
            if depth < lowest:
                # Out of a block: the arms seen so far were inside it.
                lowest, found = depth, False
        elif depth == lowest and code.startswith("=>", at):
            found = True
    return found


def excludes(code, braces, first, second):
    """True when two sibling blocks are branches of one if/else."""
    at = braces[first] + 1
    while branch := re.compile(r"\s*else\b[^{]*\{").match(code, at):
        opened = branch.end() - 1
        if opened == second:
            return True
        at = braces[opened] + 1
    return False


for dirpath, _, files in os.walk(ROOT):
    for fn in files:
        path = os.path.join(dirpath, fn)
        if not fn.endswith(".rs") or fn == "design.rs" or "test" in fn:
            continue
        if path in LEAVE_KEY_FIRST:
            continue
        with open(path) as f:
            text = f.read()
        code = OPAQUE.sub(blank, text)
        parens = pairs(code, "(", ")")
        braces = pairs(code, "{", "}")

        def blocks(at):
            return [o for o in sorted(braces) if o < at < braces[o]]

        def in_sequence(a, b):
            one, two = blocks(a), blocks(b)
            left = [o for o in one if o not in two]
            # A block that returns never reaches the code behind it.
            for o in left:
                for leave in re.finditer(r"\breturn\b", code[a : braces[o]]):
                    if blocks(a + leave.start())[-1] == o:
                        return False
            if other_arm(code, a, b):
                return False
            for x, y in zip(one, two):
                if x != y:
                    return not excludes(code, braces, x, y)
            return True

        def around(at):
            """Where each block or if/else chain around `at` ends, up to the one
            whose value goes to a variable. That one comes with its name."""
            found = []
            for opened in reversed(blocks(at)):
                end = braces[opened]
                while branch := re.compile(r"\s*else\b[^{]*\{").match(code, end + 1):
                    end = braces[branch.end() - 1]
                first = opened
                while re.search(r"\}\s*else\b[^{}]*$", code[:first]):
                    closed = code.rindex("}", 0, first)
                    first = next(o for o, c in braces.items() if c == closed)
                name = BRANCH_VALUE.search(code[:first])
                found.append((end, name.group(1) if name else None))
                if name:
                    break
            return found

        grown = {}  # footer variable -> the calls made on it so far
        branches = []  # (end of the if or match, variable or None, calls)
        last_end, calls = None, []
        for m in CALL.finditer(code):
            opening = m.end() - 1
            if opening not in parens:
                continue
            args = text[m.end() : parens[opening]]
            if last_end is None or code[last_end : m.start()].strip():
                # A new chain. It adds to the calls its variable already has,
                # unless the variable was given another footer since. Every
                # function has its own variables.
                since = last_end or 0
                if re.search(r"\bfn\s+\w", code[since : m.start()]):
                    grown, branches = {}, []
                ended = [b for b in branches if b[0] < m.start()]
                branches = [b for b in branches if b not in ended]
                for name in {b[1] for b in ended if b[1]}:
                    grown[name] = [c for b in ended if b[1] == name for c in b[2]]
                for moved in MOVED.finditer(code, since, m.start()):
                    grown[moved.group(1)] = list(grown.get(moved.group(2), []))
                receiver = RECEIVER.search(code, 0, m.start())
                name = receiver.group(1) if receiver else ""
                calls = list(grown.get(name, []))
                target = TARGET.search(code, 0, receiver.start()) if receiver else None
                # `if a { .. } else { .. }.action(..)` goes on from every branch.
                behind = len(code[: m.start()].rstrip()) - 1
                values = [b for b in ended if b[0] == behind]
                calls += [c for b in values for c in b[2]]
                if target:
                    grown[target.group(2)] = calls
                elif named := [b[1] for b in values if b[1]]:
                    grown[named[0]] = calls
                else:
                    branches += [(end, name, calls) for end, name in around(m.start())]
            is_exit = bool(EXIT_KEY.match(args.strip()) or EXIT_LABEL.search(args))
            line = text.count("\n", 0, m.start()) + 1
            shown = " ".join(args.split())
            before = [c for c in calls if in_sequence(c[0], m.start())]
            if m.group(1) == "primary" and any(c[1] == "action" for c in before):
                violations.append(
                    f"{path}:{line}: .primary({shown}) comes after an .action(...)."
                )
            for _, _, leaves, leave_line, leave_shown in before:
                if leaves:
                    violations.append(
                        f"{path}:{line}: .{m.group(1)}({shown}) follows the exit chip "
                        f"({leave_shown}) of line {leave_line}."
                    )
            calls.append((m.start(), m.group(1), is_exit, line, shown))
            last_end = parens[opening] + 1

if violations:
    print("ERROR: footer chip ordering violation(s):")
    for v in violations:
        print("  " + v)
    print()
    print("  Canonical order: primary first, secondary actions middle, exit (Esc/Ctrl+C) last.")
    print("  On a narrow screen leave an optional hint out before Esc is pushed off the row.")
    sys.exit(1)
PY

# 16. Footer exit-label drift — Esc/Ctrl+C must use one of close/back/cancel.
#
# Convention:
#   close  — read-only viewers (snippet output, key detail, jump bar)
#   back   — list overlays in a navigation stack (key list, containers,
#            tag picker, provider list)
#   cancel — forms with unsaved input (host form, snippet form, etc.)
#
# Other verbs are allowed only when the screen has its own non-generic
# semantics (multi-select uses `clear` to convey "drop selection"; that
# is recorded in the allowlist below).
EXIT_VERB_ALLOWLIST="clear|done"
BAD_EXIT=$(grep -rEn '\.action\(\s*"(Esc|Ctrl\+C)"\s*,\s*"\s*[a-z]+' src/ui/ --include='*.rs' \
    | grep -vE '\.action\(\s*"(Esc|Ctrl\+C)"\s*,\s*"\s*(close|back|cancel|'"$EXIT_VERB_ALLOWLIST"')\s*"' \
    | grep -v 'design\.rs' || true)
if [ -n "$BAD_EXIT" ]; then
    echo "ERROR: footer exit-label uses an unrecognised verb."
    echo "       Use 'close' (viewer), 'back' (list overlay), or 'cancel' (form)."
    echo "       Allowlist for screen-specific verbs: $EXIT_VERB_ALLOWLIST"
    echo "$BAD_EXIT"
    exit 1
fi

# 17. theme::footer_key() may only appear in approved files.
#
# Design system rule: footer_key() renders the inverted keycap style.
# Legitimate uses are footer action chips (built via design::Footer) and
# content-level keycap hints (welcome screen, confirm-dialog Enter/?/I
# hints, host-list tag-mode `tag:` / `tag=` labels). Applying footer_key()
# to regular prose creates a keycap look-alike that the user mistakes for
# a pressable hint.
#
# Files allowed to call `theme::footer_key()`:
# - design.rs              the Footer builder uses it for action chips
# - mod.rs                 legacy helpers + jump bar footer
# - theme.rs               function definition
# - host_list.rs           content-level "tag:" / "tag=" mode hints
# - confirm_dialog.rs      content-level Enter / ? / I keycap hints
if grep -rEn 'theme::footer_key\(\)' src/ui/ --include='*.rs' \
    | grep -v 'design\.rs' \
    | grep -v 'mod\.rs' \
    | grep -v 'theme\.rs' \
    | grep -v 'host_list\.rs' \
    | grep -v 'confirm_dialog\.rs' \
    | grep -v '_tests\.rs' \
    | grep -q .; then
    echo "ERROR: theme::footer_key() used outside the approved files."
    echo "       Keycap styling is reserved for footer action chips and"
    echo "       documented content-level hints. Move action chips through"
    echo "       design::Footer; for new keycap-looking content, extend the"
    echo "       allowlist in scripts/check-design-system.sh check 17."
    grep -rEn 'theme::footer_key\(\)' src/ui/ --include='*.rs' \
        | grep -v 'design\.rs' \
        | grep -v 'mod\.rs' \
        | grep -v 'theme\.rs' \
        | grep -v 'host_list\.rs' \
        | grep -v 'confirm_dialog\.rs' \
        | grep -v '_tests\.rs'
    exit 1
fi

# 18. confirm_footer_destructive verbs must be action verbs on both sides.
#
# Stakes test for destructive confirm dialogs: render action verbs on both
# yes and no chips so the user understands what each choice does without
# re-reading the prompt. Generic placeholders (yes/no/y/n/ok) break that
# contract: the no-side reads like "abandon" instead of like the action
# that will happen on the system if the user picks it.
#
# Canonical pairs: (delete,keep), (sign,skip), (push,keep), (purge,keep),
# (reset,keep), (import,skip), (restart,keep), (stop,keep), (copy,skip),
# (discard,keep).
python3 - <<'PY' || exit 1
import re, sys, os

ROOT = "src/ui"
BANNED = {"yes", "no", "y", "n", "ok", "cancel"}
violations = []

for dirpath, _, files in os.walk(ROOT):
    for fn in files:
        if not fn.endswith(".rs"):
            continue
        if "test" in fn or fn == "design.rs":
            continue
        path = os.path.join(dirpath, fn)
        with open(path) as f:
            text = f.read()
        for m in re.finditer(
            r'confirm_footer_destructive\(\s*"([^"]+)"\s*,\s*"([^"]+)"\s*\)',
            text,
        ):
            yes_verb, no_verb = m.group(1), m.group(2)
            offenders = [v for v in (yes_verb, no_verb) if v in BANNED]
            if offenders:
                violations.append(
                    f"{path}: confirm_footer_destructive({yes_verb!r}, {no_verb!r}) "
                    f"uses generic verb(s) {offenders}. Pick action verbs both sides."
                )

if violations:
    print("ERROR: confirm-footer verb pair violation(s):")
    for v in violations:
        print("  " + v)
    print()
    print("  Stakes test: destructive confirms render action verbs both")
    print("  sides (e.g. 'delete'/'keep', 'sign'/'skip'). Generic verbs")
    print("  like 'yes'/'no'/'cancel' break that contract.")
    sys.exit(1)
PY

# 19. Every public design.rs symbol must appear in docs/design-system-reference.md.
#
# Catches drift between the primitive library and its lookup-table reference.
# A primitive that callers can find by grep but cannot find by reading the
# reference doc is invisible to new contributors and to design reviews.
#
# The reference doc lives under `docs/` which is gitignored. The check is
# therefore a local-only gate: when the file is absent (e.g. CI runners or
# fresh clones), it skips with a notice instead of failing.
if [ -f docs/design-system-reference.md ]; then
    python3 - <<'PY' || exit 1
import re, sys

with open("src/ui/design.rs") as f:
    src = f.read()
with open("docs/design-system-reference.md") as f:
    doc = f.read()

names = re.findall(r"^pub (?:fn|const|struct|enum) (\w+)", src, re.M)
# Exempt a small set of internal-feeling primitives. Add justification.
exempt = {
    "Footer",            # builder type; documented under "Footer builder"
    "FieldKind",         # enum used by form_save_footer; documented under that helper
    "FormFooterMode",    # enum used by form_save_footer; documented under that helper
    "BOX_TL", "BOX_TR", "BOX_BL", "BOX_BR", "BOX_H", "BOX_V",  # internal section-card glyphs
}
missing = [n for n in names if n not in doc and n not in exempt]
if missing:
    print("ERROR: public design.rs symbols missing from docs/design-system-reference.md:")
    for n in missing:
        print("  " + n)
    print()
    print("  Document each in the reference doc, or add to the exempt set in check 19")
    print("  with a one-line justification.")
    sys.exit(1)
PY
else
    echo "Check 19 skipped: docs/design-system-reference.md not present (local-only doc)."
fi

# 20. Every Screen variant must have a visual_<snake_case_name> test.
#
# Rule: adding a new `Screen` variant requires adding a `visual_<name>`
# test. Catches the trap where the count check (9) passes only because
# both the test AND the golden file are missing.
python3 - <<'PY' || exit 1
import re, sys

with open("src/app/screen.rs") as f:
    screen_src = f.read()
with open("src/visual_regression_tests.rs") as f:
    tests_src = f.read()

# Locate the `pub enum Screen { ... }` block by brace balancing — the body
# contains nested `{ }` (e.g. `EditHost { alias: String }`), so a regex
# anchored on the closing brace would never match.
start = screen_src.find("pub enum Screen")
if start < 0:
    print("WARN: could not locate `pub enum Screen`; skipping check 20")
    sys.exit(0)
open_brace = screen_src.find("{", start)
depth = 0
end = -1
for i in range(open_brace, len(screen_src)):
    if screen_src[i] == "{":
        depth += 1
    elif screen_src[i] == "}":
        depth -= 1
        if depth == 0:
            end = i
            break
if end < 0:
    print("WARN: could not balance braces in `pub enum Screen`; skipping check 20")
    sys.exit(0)

body = screen_src[open_brace + 1 : end]
variants = set()
for line in body.splitlines():
    line = line.strip()
    if not line or line.startswith("//"):
        continue
    vm = re.match(r"(\w+)\s*[\{\(,]", line)
    if vm:
        variants.add(vm.group(1))

# A variant is considered covered when `Screen::<Variant>` appears somewhere
# in the visual regression test source.
missing = sorted(v for v in variants if f"Screen::{v}" not in tests_src)
if missing:
    print("ERROR: Screen variants without a visual_ regression test:")
    for v in missing:
        print("  Screen::" + v)
    print()
    print("  Add `visual_<snake_case_name>` in src/visual_regression_tests.rs,")
    print("  then run scripts/update-golden.sh.")
    sys.exit(1)
PY

# 21. No non-Rounded BorderType in screen code.
#
# Design system mandates BorderType::Rounded everywhere. Any other
# variant must be an explicit, documented exception.
BORDER_HITS=$(grep -rEn 'BorderType::(Plain|Thick|Double|QuadrantInside|QuadrantOutside)' \
    src/ui/ --include='*.rs' \
    | grep -v '_tests\.rs' \
    || true)
if [ -n "$BORDER_HITS" ]; then
    echo "ERROR: Non-Rounded BorderType found. Use BorderType::Rounded everywhere."
    echo "$BORDER_HITS"
    exit 1
fi

# 22. No orphan .actual files in tests/visual_golden/.
#
# `update-golden.sh` writes one .actual per test run. Stale .actual files
# from removed tests accumulate silently and pollute `git diff`. Every
# .actual file must have a matching .golden.
ORPHAN_ACTUAL=$(find tests/visual_golden -name '*.actual' -type f 2>/dev/null \
    | while read -r f; do
        golden="${f%.actual}.golden"
        if [ ! -f "$golden" ]; then
            echo "$f"
        fi
      done \
    || true)
if [ -n "$ORPHAN_ACTUAL" ]; then
    echo "ERROR: orphan .actual files in tests/visual_golden/ (no matching .golden):"
    echo "$ORPHAN_ACTUAL"
    echo
    echo "  Delete them: find tests/visual_golden -name '*.actual' -type f \\"
    echo "    | while read f; do [ -f \"\${f%.actual}.golden\" ] || rm -f \"\$f\"; done"
    exit 1
fi

# 24. Destructive `pending_delete` / `pending_*_confirm` branches must
#     render as centred popups (design::render_destructive_popup), not
#     as footer prompts under the parent overlay. Footer prompts re-
#     introduced the inconsistency that this design-system rule exists
#     to prevent — destructive confirms have one rendering shape, and
#     the shape is a centred danger-block popup with action verbs.
DESTRUCTIVE_FOOTER_HITS=$(grep -rEn 'pending_delete\.is_some\(\)|pending_discard_confirm' \
    src/ui/ --include='*.rs' \
    | grep -v 'design\.rs' \
    | grep -v '_tests\.rs' \
    | grep -v 'render_destructive_popup' \
    || true)
# For each file that has a pending_delete render branch, verify the
# branch uses render_destructive_popup. The heuristic: any file where
# `pending_delete.is_some()` appears must ALSO contain a call to
# `render_destructive_popup` within the same render path.
if [ -n "$DESTRUCTIVE_FOOTER_HITS" ]; then
    DESTRUCTIVE_FAIL=0
    for f in $(echo "$DESTRUCTIVE_FOOTER_HITS" | cut -d: -f1 | sort -u); do
        # Discard-changes confirms (form abandonment) use the dedicated
        # `render_discard_prompt` footer helper by design; they sit on
        # a different stakes tier than delete/remove confirms and are
        # exempt. Delete-style confirms must use the popup.
        if grep -q 'render_destructive_popup\|render_discard_prompt' "$f" 2>/dev/null; then
            continue
        fi
        echo "ERROR: $f branches on pending_delete/pending_*_confirm without design::render_destructive_popup"
        DESTRUCTIVE_FAIL=1
    done
    if [ "$DESTRUCTIVE_FAIL" -eq 1 ]; then
        echo "       Destructive confirms render as centred popups, not as"
        echo "       footer prompts. Use design::render_destructive_popup with"
        echo "       messages::CONFIRM_*_TITLE / _QUESTION / _DETAIL constants."
        echo "       (Form discard confirms via design::render_discard_prompt are"
        echo "       a separate, intentionally lighter stakes tier and exempt.)"
        exit 1
    fi
fi

# 23. Paragraph body content must reserve right-margin breathing room.
#
# Two failure modes are checked:
#
#  a) Inline: `Paragraph::new(text).block(block)` rendered to a full block
#     area writes the last glyph flush against the right `│` whenever the
#     longest line fills the inner width. Same with `.wrap(...)`.
#  b) Split-render: `let inner = block.inner(area)` followed by
#     `frame.render_widget(Paragraph::new(...), inner)` (or via a
#     pre-assigned paragraph variable). Same outcome, no `.block(block)`
#     on the Paragraph, so (a)'s grep doesn't see it.
#
# Render bodies via `design::render_body` / `render_body_wrapped` (which
# inset by `design::BODY_RIGHT_PAD`), or compute `design::body_area(area)`
# manually.
python3 - <<'PY' || exit 1
import re, sys, pathlib

ROOT = pathlib.Path("src/ui")
violations = []

INLINE_PAT = re.compile(r"\.block\(\s*block\s*\)")
LET_INNER = re.compile(r"\blet\s+(\w+)\s*=\s*block\.inner\(")
LET_PARA = re.compile(r"\blet\s+(?:mut\s+)?(\w+)\s*=\s*Paragraph::new\(")
FN_BOUNDARY = re.compile(r"^\s*(pub\s+)?fn\b")
RENDER_CALL = re.compile(r"\bframe\.render_widget\(")

for path in sorted(ROOT.rglob("*.rs")):
    name = path.name
    if name == "design.rs" or "test" in name:
        continue
    text = path.read_text()
    lines = text.splitlines()

    # --- (a) Inline Paragraph::new(text).block(block) without wrap/body_area
    for i, line in enumerate(lines):
        if not INLINE_PAT.search(line):
            continue
        window = "\n".join(lines[max(0, i - 3) : min(len(lines), i + 4)])
        if "body_area" in window or "render_body" in window or ".wrap(" in window:
            continue
        if "Paragraph::new(text)" not in line:
            continue
        violations.append(
            f"{path}:{i+1}: Paragraph::new(text).block(block) without wrap or body_area"
        )

    # --- (b) Split-render: Paragraph rendered into a name that came from
    # block.inner(...). Walk each function from its `let X = block.inner(...)`
    # assignment forward until the next function boundary or a new
    # block.inner assignment, tracking Paragraph variable names on the way.
    for i, line in enumerate(lines):
        m = LET_INNER.search(line)
        if not m:
            continue
        inner_name = m.group(1)
        # Whitelist: if the surrounding block definition (up to 10 lines
        # before the `let inner = block.inner(...)` line) carries an
        # explicit `.padding(Padding::new(...))`, the block already
        # supplies horizontal breathing room, and `block.inner(...)`
        # returns a rect that excludes that padding on both sides.
        block_def_window = "\n".join(lines[max(0, i - 10) : i + 1])
        if ".padding(Padding::" in block_def_window:
            continue
        paragraph_vars = set()
        target_re = re.compile(r",\s*" + re.escape(inner_name) + r"\s*[\),]")
        found_render = None
        body_area_seen = False

        for j in range(i + 1, len(lines)):
            cur = lines[j]
            if j != i and (FN_BOUNDARY.match(cur) or "block.inner(" in cur):
                break
            if "body_area" in cur or "render_body" in cur:
                body_area_seen = True
            pm = LET_PARA.search(cur)
            if pm:
                paragraph_vars.add(pm.group(1))
            if not RENDER_CALL.search(cur):
                continue
            window = "\n".join(lines[j : min(len(lines), j + 4)])
            if not target_re.search(window):
                continue
            has_paragraph = "Paragraph::new(" in window or any(
                re.search(r"\b" + re.escape(v) + r"\b", window) for v in paragraph_vars
            )
            if has_paragraph:
                found_render = j
                break

        if found_render is not None and not body_area_seen:
            violations.append(
                f"{path}:{found_render+1}: Paragraph rendered into `{inner_name}` "
                f"(= block.inner(...) at line {i+1}) without body_area inset"
            )

if violations:
    print("ERROR: paragraph body content without right-margin breathing room:")
    for v in violations:
        print("  " + v)
    print()
    print("  Use design::render_body_wrapped(frame, area, block, lines) for prose,")
    print("  design::render_body(frame, area, block, lines) for pre-sized rows,")
    print("  or `let inner = design::body_area(area);` for split-render layouts.")
    sys.exit(1)
PY

echo "Design system checks: OK"
