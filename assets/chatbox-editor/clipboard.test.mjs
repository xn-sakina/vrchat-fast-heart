import assert from "node:assert/strict";
import { test } from "node:test";
import { installClipboard } from "./clipboard.js";

function clipboardFixture(macOS) {
  const container = new EventTarget();
  const messages = [];
  const changes = [];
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
  const completeClipboard = installClipboard(container, view, model, {
    macOS, maxBytes: 30, queueSize: 2,
    send: (operation) => messages.push(JSON.parse(JSON.stringify(operation))),
  });
  return { container, messages, changes, completeClipboard };
}

function markTrusted(event) {
  return Object.defineProperty(event, "isTrusted", { value: true });
}

test("macOS uses the physical shortcut when an IME reports non-Latin text", () => {
  const { container, messages } = clipboardFixture(true);
  const event = Object.assign(new Event("keydown", { cancelable: true }), {
    key: "中", code: "KeyC", metaKey: true,
  });
  assert.equal(container.dispatchEvent(event), true);
  assert.deepEqual(messages, []);
  assert.equal(container.dispatchEvent(markTrusted(event)), false);
  assert.deepEqual(messages, [{ type: "copy", text: "字🎧\n\"quoted\"" }]);
});

test("clipboard DOM events use host text and cut waits for a successful write", () => {
  const { container, messages, changes, completeClipboard } = clipboardFixture(false);
  const clipboardEvent = (type) => container.dispatchEvent(markTrusted(new Event(type, { cancelable: true })));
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
