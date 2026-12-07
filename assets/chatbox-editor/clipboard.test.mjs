import assert from "node:assert/strict";
import { test } from "node:test";
import { installClipboard } from "./clipboard.js";

function clipboardFixture(t, macOS) {
  const container = new EventTarget();
  const messages = [];
  const changes = [];
  const previousWindow = globalThis.window;
  globalThis.window = { ipc: { postMessage: (body) => messages.push(JSON.parse(body)) } };
  t.after(() => { globalThis.window = previousWindow; });

  const selection = {
    startLineNumber: 1, startColumn: 1,
    isEmpty: () => false,
    equalsSelection: (other) => other === selection,
  };
  const model = {
    getEOL: () => "\n",
    getValueInRange: () => "字🎧\n\"quoted\"",
    getVersionId: () => 1,
  };
  const view = {
    hasTextFocus: () => true,
    getRawOptions: () => ({ readOnly: false }),
    getSelections: () => [selection],
    trigger: (_source, command, args) => changes.push({ command, args }),
  };
  const completeClipboard = installClipboard(container, view, model, macOS);
  return { container, messages, changes, completeClipboard };
}

test("macOS uses the physical shortcut when an IME reports non-Latin text", (t) => {
  const { container, messages } = clipboardFixture(t, true);
  const event = Object.assign(new Event("keydown", { cancelable: true }), {
    key: "中", code: "KeyC", metaKey: true,
  });
  assert.equal(container.dispatchEvent(event), false);
  assert.deepEqual(messages, [{ type: "copy", text: "字🎧\n\"quoted\"" }]);
});

test("clipboard DOM events use host text and cut waits for a successful write", (t) => {
  const { container, messages, changes, completeClipboard } = clipboardFixture(t, false);
  const clipboardEvent = (type) => container.dispatchEvent(new Event(type, { cancelable: true }));
  assert.equal(clipboardEvent("copy"), false);
  assert.equal(clipboardEvent("cut"), false);
  assert.equal(clipboardEvent("paste"), false);

  const text = "字🎧\n\"quoted\"";
  assert.deepEqual(messages, [
    { type: "copy", text }, { type: "cut", id: 1, text }, { type: "paste", id: 2 },
  ]);
  completeClipboard(1, false);
  assert.deepEqual(changes, []);
  completeClipboard(2, "external\r\n中文");
  assert.deepEqual(changes, [{ command: "paste", args: { text: "external\r\n中文" } }]);

  clipboardEvent("cut");
  completeClipboard(3, true);
  assert.deepEqual(changes.at(-1), { command: "cut", args: undefined });
});
