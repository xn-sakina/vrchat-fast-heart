/** @import { OscContext } from "vrchat-fast-heart/osc" */

/** @param {OscContext} ctx */
function send_osc_chat_message(ctx) {
  const { bpm, bpm_history } = ctx;
  let trend = "";
  if (bpm_history.length >= 3) {
    const [a, b, c] = bpm_history.slice(-3);
    if (a < b && b < c) trend = "↑";
    else if (a > b && b > c) trend = "↓";
  }

  const value = `${bpm}${trend}`;
  const pick = (...options) => options[Math.floor(Math.random() * options.length)];
  const wrap = (heart, count) => {
    const side = heart.repeat(count);
    return `${side} ${value} ${side}`;
  };

  let text;
  if (bpm < 70) text = `♡ ${value}`;
  else if (bpm < 80) text = `❤️ ${value}`;
  else if (bpm < 100) text = `💕 ${value} 💕`;
  else if (bpm < 150) text = pick(wrap("❤️", 3), wrap("💕", 3));
  else text = pick(wrap("❤️", 4), wrap("💕", 4), `LOVE ❤️ ${value} ❤️ LOVE`);

  // The second argument submits the message. The third controls the notification sound.
  // VRChat chat text is limited to 144 UTF-16 code units.
  ctx.send_osc({ path: "/chatbox/input", params: [text, true, false] });
}

/** @param {OscContext} ctx */
function send_custom_params(ctx) {
  // Add calls to ctx.send_osc here.
}

/** @param {OscContext} ctx */
function main(ctx) {
  send_osc_chat_message(ctx);
  send_custom_params(ctx);
}
