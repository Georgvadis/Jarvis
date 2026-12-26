function logLevel(line) {
  const s = String(line || "").trim();
  if (/^(?:\d{4}\/\d\d\/\d\d \d\d:\d\d:\d\d(?:\.\d+)?\s+)?\[ERR\]/i.test(s)) return "bad";
  if (/^(?:\d{4}\/\d\d\/\d\d \d\d:\d\d:\d\d(?:\.\d+)?\s+)?\[WARN\]/i.test(s)) return "warn";
  if (/^(?:\d{4}\/\d\d\/\d\d \d\d:\d\d:\d\d(?:\.\d+)?\s+)?trace:\s*\[/i.test(s)) return "";
  if (/^(?:\d{4}\/\d\d\/\d\d \d\d:\d\d:\d\d(?:\.\d+)?\s+)?wake-verify:/i.test(s)) return "";
  if (/panic|fatal|не открылся/i.test(s)) return "bad";
  if (/ошибк|error|fail|не получилось|не удалось/i.test(s)) return "bad";
  if (/предупрежд|повтор/i.test(s)) return "warn";
  return "";
}

export function shortLogTime(raw) {
  const m = /(\d\d:\d\d:\d\d)/.exec(String(raw || ""));
  return m ? m[1] : "";
}

export function parseLogLine(line) {
  const match = /^(\d{4}\/\d\d\/\d\d |\[[\d:]+\] \[)?(\S*\s?\d\d:\d\d:\d\d(?:\.\d+)?\]?)?(.*)$/.exec(line) || [];
  const time = (match[1] || "") + (match[2] || "");
  return {
    time,
    shortTime: shortLogTime(time),
    message: match[3] ?? line,
    level: logLevel(line),
  };
}

// Короткая строка для главной: время — только минуты и секунды.
export function parseShortLogLine(line) {
  const match = /^\d{4}\/\d\d\/\d\d \d\d:(\d\d:\d\d)(?:\.\d+)? (.*)$/.exec(line);
  if (!match) return parseLogLine(line);
  const [, time, message] = match;
  return { time, message, level: logLevel(message) };
}
