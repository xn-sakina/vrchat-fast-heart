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
