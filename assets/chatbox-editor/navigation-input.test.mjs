import assert from "node:assert/strict";
import { test } from "node:test";
import { setTimeout as wait } from "node:timers/promises";
import { installNavigationInput } from "./navigation-input.js";

function fixture() {
  const area = new EventTarget();
  const moves = [];
  installNavigationInput(area, {
    hasTextFocus: () => true,
    trigger: (_source, command) => moves.push(command),
  });
  const send = (type, fields = {}, cancelable = true) =>
    area.dispatchEvent(Object.assign(new Event(type, { cancelable }), fields));
  const text = (data, fields) => send("beforeinput", { inputType: "insertText", data, ...fields });
  const key = (key, fields) => send("keydown", { key, code: "ArrowLeft", ...fields });
  return { area, moves, send, text, key };
}

test("a standalone legacy input moves once and is never inserted", async () => {
  const { moves, text } = fixture();
  assert.equal(text("\x1c"), false);
  assert.equal(text("\x1d"), false);
  assert.equal(text("\x1e"), false);
  assert.equal(text("\x1f"), false);
  assert.equal(text("中"), true);
  assert.equal(text("\x1c", { inputType: "insertFromPaste" }), true);
  await wait(65);
  assert.deepEqual(moves, ["cursorLeft", "cursorRight", "cursorUp", "cursorDown"]);
});

test("a native arrow owns the gesture with either delivery order", async () => {
  for (const textFirst of [true, false]) {
    const { moves, key, text, send } = fixture();
    if (textFirst) assert.equal(text("\x1c"), false);
    assert.equal(key("ArrowLeft"), true);
    send("keyup", { key: "ArrowLeft", code: "ArrowLeft" });
    if (!textFirst) assert.equal(text("\x1c"), false);
    await wait(65);
    assert.deepEqual(moves, []);
  }
});

test("physical arrows preserve intentional key repeat and selection", () => {
  const { key, moves } = fixture();
  assert.equal(key("\x1c", { shiftKey: true }), false);
  assert.equal(key("ArrowLeft"), false);
  assert.equal(key("ArrowLeft", { repeat: true }), true);
  assert.deepEqual(moves, ["cursorLeftSelect"]);
});

test("noncancelable text restores the DOM buffer before Monaco sees it", async () => {
  const { area, moves, send } = fixture();
  area.value = "abc";
  area.selectionStart = area.selectionEnd = 1;
  area.setSelectionRange = (start, end) => {
    area.selectionStart = start;
    area.selectionEnd = end;
  };
  let delivered = false;
  area.addEventListener("input", () => { delivered = true; });
  const input = { inputType: "insertText", data: "\x1d" };
  send("beforeinput", input, false);
  area.value = "a\x1dbc";
  send("input", input, false);
  assert.equal(area.value, "abc");
  assert.equal(delivered, false);
  await wait(65);
  assert.deepEqual(moves, ["cursorRight"]);
});
