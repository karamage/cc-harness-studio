// GitHub API からスター数を取得してスターボタンへ表示する。
(async () => {
  const KEY = "cc-harness-studio-stars";
  const MIN_SHOWN = 1;
  // キャッシュの有効期限（GitHub API の max-age=60 に合わせる）
  const TTL_MS = 60 * 1000;
  const load = async () => {
    try {
      // 期限切れのキャッシュは使わず、最新のスター数を取り直す
      const cached = JSON.parse(sessionStorage.getItem(KEY));
      if (cached && typeof cached.count === "number" && Date.now() - cached.at < TTL_MS) return cached.count;
    } catch {
      // ignore storage errors
    }
    const res = await fetch("https://api.github.com/repos/karamage/cc-harness-studio", {
      headers: { Accept: "application/vnd.github+json" },
      cache: "no-cache",
    });
    if (!res.ok) return null;
    const { stargazers_count: count } = await res.json();
    try {
      sessionStorage.setItem(KEY, JSON.stringify({ count, at: Date.now() }));
    } catch {
      // ignore
    }
    return count;
  };

  try {
    const count = await load();
    if (typeof count !== "number" || count < MIN_SHOWN) return;
    const text = new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 }).format(count);
    for (const el of document.querySelectorAll("[data-stars]")) {
      el.textContent = text;
      el.hidden = false;
    }
  } catch {
    // keep button without count
  }
})();
