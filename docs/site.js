(() => {
  const $ = (selector) => document.querySelector(selector);
  const all = (selector) => Array.from(document.querySelectorAll(selector));
  const ja = document.documentElement.lang === "ja";
  const tr = (en, jp) => ja ? jp : en;
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const press = (buttons, selected) => {
    for (const button of buttons) button.setAttribute("aria-pressed", button === selected);
  };

  // メニュー、配布ファイル、分解図の吹き出しは同時に一つだけ開く。
  const menu = $(".menu");
  const download = $(".download");
  const pins = all(".pin");
  function expand(button, open) {
    button.setAttribute("aria-expanded", open);
    if (button !== menu) button.nextElementSibling.hidden = !open;
  }
  function closeOthers(target) {
    if (!menu.contains(target)) expand(menu, false);
    if (!download.contains(target)) download.open = false;
    for (const pin of pins) {
      if (!pin.parentElement.contains(target)) expand(pin, false);
    }
  }
  for (const button of [menu, ...pins]) {
    button.addEventListener("click", () => {
      const open = button.getAttribute("aria-expanded") === "false";
      expand(button, open);
      if (button === menu && open) $("#nav a").focus({ preventScroll: true });
    });
  }
  document.addEventListener("click", (event) => {
    closeOthers(event.target.closest("a") ? null : event.target);
  });
  document.addEventListener("focusin", (event) => {
    if (!event.target.closest("#nav")) closeOthers(event.target);
  });
  document.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    const trigger = $(".pin[aria-expanded=true], .menu[aria-expanded=true], .download[open] summary");
    if (trigger) {
      closeOthers(null);
      trigger.focus({ preventScroll: true });
    }
  });
  $(".locale").addEventListener("click", (event) => {
    event.currentTarget.hash = location.hash;
  });
  const sections = all("#nav a[href^='#']").map(link => ({
    link, section: document.querySelector(link.hash),
  }));
  let activeLink;
  function markSection() {
    const y = Math.min(window.innerHeight / 3, 280);
    const next = sections.find(({ section }) => {
      const rect = section.getBoundingClientRect();
      return rect.top <= y && rect.bottom > y;
    })?.link;
    if (next === activeLink) return;
    activeLink?.removeAttribute("aria-current");
    next?.setAttribute("aria-current", "location");
    activeLink = next;
  }
  markSection();
  window.addEventListener("scroll", markSection, { passive: true });

  // ポインターの位置に合わせ、図と注釈を一緒にわずかに傾ける。
  const art = $(".art");
  $(".machine").addEventListener("pointermove", (event) => {
    if (reduced.matches || event.pointerType !== "mouse" || $(".pin[aria-expanded=true]")) return;
    const rect = event.currentTarget.getBoundingClientRect();
    const x = (event.clientX - rect.left) / rect.width - 0.5;
    const y = (event.clientY - rect.top) / rect.height - 0.5;
    art.style.transform = `perspective(1100px) rotateX(${-4 * y}deg) rotateY(${5 * x}deg)`;
  });
  $(".machine").addEventListener("pointerleave", () => art.style.removeProperty("transform"));

  // 画面を切り替える間も直前の画像を表示する。
  const views = all(".views button");
  const screen = $(".screen");
  const dialog = $("dialog");
  let current = 0;
  function selectView(button) {
    current = views.indexOf(button);
    press(views, button);
    $(".caption").textContent = button.dataset.caption;
    const next = new Image(2880, 1800);
    next.alt = button.textContent;
    next.onload = () => {
      if (button !== views[current]) return;
      screen.querySelector("img").replaceWith(next);
      if (!reduced.matches) next.animate([{ opacity: .5 }, { opacity: 1 }], { duration: 260 });
    };
    next.src = button.dataset.image;
  }
  for (const button of views) button.onclick = () => selectView(button);
  $(".prev").onclick = () => selectView(views.at(current - 1));
  $(".next").onclick = () => selectView(views[(current + 1) % views.length]);
  for (const link of all("[data-view]")) {
    link.onclick = () => selectView(document.getElementById(link.dataset.view));
  }
  function followHash() {
    const target = document.getElementById(location.hash.slice(1));
    if (views.includes(target)) selectView(target);
    if (target === $("#boundary")) target.open = true;
  }
  window.addEventListener("hashchange", followHash);
  followHash();
  screen.onclick = () => {
    const large = new Image(2880, 1800);
    large.alt = views[current].textContent;
    large.src = views[current].dataset.image;
    $(".zoom").replaceChildren(large);
    dialog.showModal();
    $(".zoom").scrollTo(0, 0);
  };
  $(".close").onclick = () => dialog.close();
  dialog.onclick = (event) => { if (event.target === dialog) dialog.close(); };

  // pocket-ledger のファイルとルールを使った簡易シミュレーション。入力値は送信しない。
  const presets = all("[data-path]");
  const pathInput = $("#path");
  const taskInput = $("#task");
  const hook = $("#hook");
  const verdict = $(".verdict");
  function simulate() {
    const target = pathInput.value.trim().replaceAll("\\", "/").replace(/^\.\//, "");
    const task = taskInput.value.toLowerCase();
    press(presets, presets.find(b => b.dataset.path === target && b.dataset.task === taskInput.value));
    const layers = [
      ["AGENTS.md", 179],
      ["↳ docs/architecture.md", 20],
      ["↳ docs/conventions.md", 0],
      ["CLAUDE.md", 138],
      [tr("Skill metadata", "スキルのメタデータ"), 101],
      ["MCP · postgres, github", 900],
    ];
    if (target.startsWith("packages/api/")) {
      layers.push(["packages/api/AGENTS.md", 42], [".claude/rules/api-security.md", 82]);
    }
    if (/migrat|drizzle|マイグレーション/.test(task)) layers.push(["db-migration/SKILL.md", 45]);
    if (/test|テスト/.test(task)) layers.push(["write-tests/SKILL.md", 19]);
    if (/release|publish|リリース/.test(task)) layers.push(["release/SKILL.md", 53]);
    const total = layers.reduce((sum, [, tokens]) => sum + tokens, 0);
    $("output").textContent = total.toLocaleString("en-US") + " / 12,000";
    $(".meter").style.setProperty("--used", total / 120 + "%");
    $(".layers").replaceChildren(...layers.map(([name, tokens]) => {
      const row = document.createElement("li");
      row.textContent = name;
      const amount = document.createElement("span");
      amount.textContent = tokens || tr("Missing", "参照切れ");
      if (!tokens) row.className = "missing";
      row.append(amount);
      return row;
    }));

    let result;
    if (!target) {
      result = ["idle", tr("Waiting", "入力待ち"), "", tr("Enter a file path to check it.", "ファイルパスを入力してください。")];
    } else if (/^\.env($|\.)/.test(target)) {
      result = ["deny", tr("Read denied", "読み取り拒否"), "permissions.deny", tr("This project denies reads of .env and .env.* at the repository root.", "このプロジェクトではルートの .env と .env.* の読み取りを禁止しています。")];
    } else if (!hook.checked) {
      result = target.includes("packages/api/drizzle/")
        ? ["soft", tr("Edit allowed", "編集を許可"), "AGENTS.md", tr("The written rule still says to avoid manual edits, but no hook stops the agent from changing the SQL.", "指示書には手動編集を禁止するルールが残っていますが、SQLの変更を止めるフックは動きません。")]
        : ["pass", tr("Edit allowed", "編集を許可"), tr("Hook off", "フック無効"), tr("The sample hook is off. This path is outside the generated SQL directory.", "フックはオフです。このファイルは生成されたSQLのディレクトリ外です。")];
    } else if (target.includes("packages/api/drizzle/")) {
      result = ["block", tr("Edit blocked", "編集をブロック"), "PreToolUse · exit 2", tr("The hook protects generated SQL. Change the schema and run the db-migration skill instead.", "生成されたSQLはフックで保護されています。スキーマを変更し、db-migration スキルを実行してください。")];
    } else {
      result = ["pass", tr("Edit allowed", "編集を許可"), "PreToolUse · exit 0", tr("The path is outside the generated SQL directory. The sample hook allows the edit.", "生成されたSQLのディレクトリ外なので、サンプルのフックは編集を許可します。")];
    }
    const [state, label, code, message] = result;
    verdict.dataset.state = state;
    $(".verdict strong").textContent = label;
    $(".verdict code").textContent = code;
    $(".verdict p").textContent = message;
  }
  for (const button of presets) {
    button.onclick = () => {
      pathInput.value = button.dataset.path;
      taskInput.value = button.dataset.task;
      simulate();
    };
  }
  pathInput.oninput = taskInput.oninput = simulate;
  hook.onchange = simulate;
  simulate();

  // CLIから書き出した差分を読み込む。実際の設定ファイルには触れない。
  const clients = all("[data-client]");
  const patch = $(".patch");
  const command = $(".command code");
  const feedback = $(".command span");
  let previews;
  function selectClient(button) {
    const { client, server } = button.dataset;
    press(clients, button);
    feedback.textContent = "";
    command.textContent = `cargo run --locked -p hc-mcp -- examples/mcp-drift --to ${client} --server ${server}`;
    if (!previews) return;
    patch.replaceChildren(...previews[server].trimEnd().split("\n").map(line => {
      const row = document.createElement("span");
      row.textContent = line;
      if (line.startsWith("+") && !line.startsWith("+++")) row.className = "added";
      return row;
    }));
  }
  for (const button of clients) button.onclick = () => selectClient(button);
  selectClient(clients[0]);
  async function loadDiff() {
    try {
      const response = await fetch($("#mcp").dataset.demo);
      if (!response.ok) throw new Error(response.status);
      previews = await response.json();
      selectClient($(".clients [aria-pressed=true]"));
    } catch {
      patch.textContent = tr("Sample unavailable. Reload to try again.", "サンプルを取得できませんでした。再読み込みしてください。");
    }
  }
  loadDiff();
  let copyTimer;
  $(".copy").onclick = async () => {
    try {
      await navigator.clipboard.writeText(command.textContent);
      feedback.textContent = tr("Copied", "コピーしました");
    } catch {
      window.getSelection().selectAllChildren(command);
      feedback.textContent = tr("Text selected. Copy manually.", "選択したテキストをコピーしてください");
    }
    clearTimeout(copyTimer);
    copyTimer = setTimeout(() => feedback.textContent = "", 2400);
  };
})();
