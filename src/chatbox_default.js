/**
 * Builds an OSC chat message for the current heart-rate reading.
 * @param {Object} reading - The current heart-rate reading and its history.
 * @param {number} reading.bpm - The current heart rate in beats per minute.
 * @param {number[]} reading.bpm_history - Up to 16 readings, oldest first, including the current reading.
 * @returns {string} The OSC chat message. Messages longer than 144 characters are truncated.
 */
function render({ bpm, bpm_history }) {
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

  if (bpm < 70) return `♡ ${value}`;
  if (bpm < 80) return `❤️ ${value}`;
  if (bpm < 100) return `💕 ${value} 💕`;
  if (bpm < 150) return pick(wrap("❤️", 3), wrap("💕", 3));
  return pick(wrap("❤️", 4), wrap("💕", 4), `LOVE ❤️ ${value} ❤️ LOVE`);
}
