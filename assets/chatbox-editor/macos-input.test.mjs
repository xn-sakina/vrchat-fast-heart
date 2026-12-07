import assert from "node:assert/strict";
import { test } from "node:test";
import { installMacInput } from "./macos-input.js";

function inputFixture() {
  const area = new EventTarget();
  const commands = [];
  installMacInput(area, {
    trigger: (_source, command) => commands.push(command),
  }, () => true);
  const send = (type, values, cancelable = true) => {
    const event = Object.assign(new Event(type, { cancelable }), values);
    return area.dispatchEvent(event);
  };
  return { area, commands, send };
}

test("legacy arrow keydown uses the physical direction and selection modifier", () => {
  const { commands, send } = inputFixture();
  assert.equal(send("keydown", { key: "\x1d", code: "ArrowLeft", shiftKey: true }), false);
  assert.equal(send("keydown", { key: "\x1d", code: "KeyK", ctrlKey: true }), true);
  assert.equal(send("keydown", { key: "ArrowLeft", code: "ArrowLeft" }), true);
  assert.deepEqual(commands, ["cursorLeftSelect"]);
});

test("an IME can commit the four legacy arrow characters without a keydown", () => {
  const { commands, send } = inputFixture();
  for (const data of ["\x1c", "\x1d", "\x1e", "\x1f"]) {
    assert.equal(send("beforeinput", { inputType: "insertText", data }), false);
  }
  assert.equal(send("beforeinput", { inputType: "insertFromPaste", data: "\x1c" }), true);
  assert.equal(send("beforeinput", { inputType: "insertText", data: "中" }), true);
  assert.deepEqual(commands, ["cursorLeft", "cursorRight", "cursorUp", "cursorDown"]);
});

test("a noncancelable IME input cannot leak a separator into Monaco", () => {
  const { area, commands, send } = inputFixture();
  area.value = "ok";
  area.selectionStart = area.selectionEnd = 1;
  area.setSelectionRange = (start, end) => {
    area.selectionStart = start;
    area.selectionEnd = end;
  };
  let receivedByMonaco = false;
  area.addEventListener("input", () => { receivedByMonaco = true; });
  const input = { inputType: "insertCompositionText", isComposing: true, data: "\x1e" };
  send("beforeinput", input, false);
  area.value = "o\x1ek";
  send("input", input, false);
  assert.equal(area.value, "ok");
  assert.equal(area.selectionStart, 1);
  assert.equal(receivedByMonaco, false);
  assert.deepEqual(commands, []);
});

test("legacy input following a handled arrow keydown does not move the cursor again", () => {
  const { commands, send } = inputFixture();
  assert.equal(send("keydown", { key: "ArrowLeft", code: "ArrowLeft" }), true);
  assert.equal(send("beforeinput", { inputType: "insertText", data: "\x1c" }), false);
  assert.equal(send("keydown", { key: "\x1d", code: "ArrowRight" }), false);
  assert.equal(send("beforeinput", { inputType: "insertText", data: "\x1d" }), false);
  send("keyup", { key: "ArrowRight" });
  assert.equal(send("beforeinput", { inputType: "insertText", data: "\x1d" }), false);
  assert.deepEqual(commands, ["cursorRight", "cursorRight"]);
});
