/**
 * Builds an OSC chat message for the current heart-rate reading.
 * bpm is the current heart rate in beats per minute.
 * bpm_history contains up to 16 recent readings, oldest first, including bpm.
 * Return the message as a string. Messages longer than 144 characters are truncated.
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
