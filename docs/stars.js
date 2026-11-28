// GitHub API からスター数を取得してスターボタンへ表示する。
(async () => {
  const KEY = "cc-harness-studio-stars";
  const MIN_SHOWN = 1;
  const load = async () => {
    try {
      const cached = JSON.parse(sessionStorage.getItem(KEY));
      if (typeof cached === "number") return cached;
    } catch {
      // ignore storage errors
    }
    const res = await fetch("https://api.github.com/repos/karamage/cc-harness-studio", {
      headers: { Accept: "application/vnd.github+json" },
    });
    if (!res.ok) return null;
    const { stargazers_count: count } = await res.json();
    try {
      sessionStorage.setItem(KEY, JSON.stringify(count));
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
