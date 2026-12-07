/**
 * @typedef {Object} OscMessage
 * @property {string} path - OSC address, beginning with a slash. The configured BPM address is reserved.
 * @property {(number|string|boolean)[]} params - Arguments in wire order.
 * Whole numbers in the signed 32-bit range are OSC ints. Other finite numbers
 * in the float32 range are OSC floats.
 */

/**
 * @typedef {Object} OscContext
 * @property {number} bpm - The current heart rate in beats per minute.
 * @property {number[]} bpm_history - Up to 16 readings, oldest first, including the current reading.
 * @property {(message: OscMessage) => void} send_osc - Queues a message for the configured OSC target.
 * Each run can queue up to 32 messages with up to 32 arguments each and
 * 8,192 UTF-16 code units across all paths and strings.
 */

/**
 * Sends the current reading and trend to VRChat's chatbox.
 * @param {OscContext} ctx - The current reading and OSC sender.
 * @returns {void}
 */
function send_osc_chat_message(ctx) {
  const { bpm, bpm_history } = ctx;
  let trend = "";
  if (bpm_history.length >= 3) {
    const [a, b, c] = bpm_history.slice(-3);
    if (a < b && b < c) trend = "↑";
    else if (a > b && b > c) trend = "↓";
  }

  const value = `${bpm}${trend}`;
  /**
   * Picks a chat message at random.
   * @param {...string} options - Candidate messages.
   * @returns {string}
   */
  const pick = (...options) => options[Math.floor(Math.random() * options.length)];
  /**
   * Adds the same hearts on both sides of the reading.
   * @param {string} heart - The heart symbol.
   * @param {number} count - The number of hearts on each side.
   * @returns {string}
   */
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

/**
 * Queues any additional avatar parameters for the current reading.
 * @param {OscContext} ctx - The current reading and OSC sender.
 * @returns {void}
 */
function send_custom_params(ctx) {
  // Add calls to ctx.send_osc here.
}

/**
 * Runs synchronously once per heart-rate reporting interval.
 * @param {OscContext} ctx - The current reading and OSC sender.
 * @returns {void}
 */
function main(ctx) {
  send_osc_chat_message(ctx);
  send_custom_params(ctx);
}
