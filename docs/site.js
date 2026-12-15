// CC Harness Studio GitHub Pages インタラクション
(() => {
  const lang = document.documentElement.lang === "ja" ? "ja" : "en";

  // 1. スクロールでヘッダー背景を点灯
  const top = document.querySelector(".top");
  if (top) {
    const update = () => top.classList.toggle("solid", window.scrollY > 36);
    update();
    window.addEventListener("scroll", update, { passive: true });
  }

  // 2. ヒーロー Soft-to-Hard 切替ピル
  const heroNote = document.querySelector("[data-hero-note]");
  if (heroNote) {
    const btnHard = heroNote.querySelector("[data-mode=hard]");
    const btnSoft = heroNote.querySelector("[data-mode=soft]");
    const sev = heroNote.querySelector("[data-sev]");
    const status = document.querySelector("[data-hero-status]");
    const strike = document.querySelector(".hero .strike");
    const copy = {
      en: {
        hardSev: "PreToolUse · exit 2",
        softSev: "Soft prose only",
        hardMsg: "Compiled → .harness/hooks/block-drizzle-edit.sh deterministically blocks edits with exit 2.",
        softMsg: "Warning: natural-language rule only — LLMs can ignore this under long context.",
      },
      ja: {
        hardSev: "PreToolUse · exit 2",
        softSev: "自然言語のお願いのみ",
        hardMsg: "フック化済み → .harness/hooks/block-drizzle-edit.sh が終了コード 2 で確実にブロックします。",
        softMsg: "警告: AGENTS.md の記述のみ — 長文コンテキスト下の LLM は無視するリスクがあります。",
      },
    }[lang];

    const setMode = (hard) => {
      btnHard.setAttribute("aria-pressed", String(hard));
      btnSoft.setAttribute("aria-pressed", String(!hard));
      sev.textContent = hard ? copy.hardSev : copy.softSev;
      sev.classList.toggle("hard", hard);
      status.textContent = hard ? copy.hardMsg : copy.softMsg;
      status.classList.toggle("soft", !hard);
      if (strike) strike.style.backgroundSize = hard ? "100% 0.065em" : "0% 0.065em";
    };
    btnHard.addEventListener("click", () => setMode(true));
    btnSoft.addEventListener("click", () => setMode(false));
    setMode(true);
  }

  // 3. 5 ビュー・スクリーンショットシアター切替
  const screenImg = document.querySelector("[data-screen-img]");
  const screenGlow = document.querySelector("[data-screen-glow]");
  const caption = document.querySelector("[data-screen-caption]");
  const tabBtns = [...document.querySelectorAll("[data-view-tab]")];
  if (screenImg && tabBtns.length) {
    const selectTab = (btn) => {
      tabBtns.forEach((b) => b.setAttribute("aria-pressed", String(b === btn)));
      screenImg.src = btn.dataset.src;
      screenImg.alt = btn.dataset.alt || "";
      if (screenGlow) screenGlow.src = btn.dataset.src;
      if (caption) caption.textContent = btn.dataset.caption || "";
    };
    tabBtns.forEach((b) => b.addEventListener("click", () => selectTab(b)));
  }

  // 4. スクロール連動 5 ステップ解説
  const stage = document.querySelector("[data-flow-stage]");
  const stepsWrap = document.querySelector(".steps");
  if (stage && stepsWrap) {
    const steps = [...stepsWrap.querySelectorAll(".step")];
    const titleEl = stage.querySelector("[data-stage-title]");
    const subEl = stage.querySelector("[data-stage-sub]");
    const pillEl = stage.querySelector("[data-stage-pill]");
    const codeEl = stage.querySelector("[data-stage-code]");
    const stateEl = stage.querySelector("[data-stage-state]");
    const badgeEl = stage.querySelector("[data-stage-badge]");

    const activate = (el) => {
      const idx = steps.indexOf(el);
      steps.forEach((s, i) => {
        s.classList.toggle("on", s === el);
        s.classList.toggle("done", i < idx);
      });
      stage.dataset.tone = el.dataset.tone || "sky";
      titleEl.textContent = el.dataset.title || "";
      subEl.textContent = el.dataset.sub || "";
      pillEl.textContent = el.dataset.pill || "";
      codeEl.textContent = (el.dataset.code || "").replace(/\\n/g, "\n");
      stateEl.textContent = el.dataset.state || "";
      badgeEl.textContent = el.dataset.badge || "";
    };

    stepsWrap.classList.add("live");
    activate(steps[0]);
    steps.forEach((s) => s.addEventListener("click", () => activate(s)));

    const io = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (e.isIntersecting) activate(e.target);
        }
      },
      { rootMargin: "-42% 0px -48% 0px" },
    );
    steps.forEach((s) => io.observe(s));
  }

  // 5. インタラクティブ Context Stack & Hook Guardrail シミュレータ
  const pathInput = document.querySelector("[data-sim-path]");
  const taskInput = document.querySelector("[data-sim-task]");
  const wfBar = document.querySelector("[data-wf-bar]");
  const wfList = document.querySelector("[data-wf-list]");
  const wfTotal = document.querySelector("[data-wf-total]");
  const verdictBox = document.querySelector("[data-verdict-box]");
  const verdictHead = document.querySelector("[data-verdict-head]");
  const verdictExit = document.querySelector("[data-verdict-exit]");
  const verdictMsg = document.querySelector("[data-verdict-msg]");
  const presetBtns = [...document.querySelectorAll("[data-sim-preset]")];

  if (pathInput && wfBar && wfList) {
    const BUDGET = 12000;
    const isJa = lang === "ja";

    const renderSim = () => {
      const target = (pathInput.value || "").trim().replace(/^\.\//, "");
      const task = (taskInput?.value || "").toLowerCase();

      const layers = [
        { phase: "Always-On Root", path: "AGENTS.md", tokens: 179, color: "#38bdf8", broken: false },
        { phase: "@import", path: "docs/architecture.md", tokens: 20, color: "#2dd4bf", broken: false },
        { phase: "@import (Broken)", path: "docs/conventions.md", tokens: 0, color: "#fb7185", broken: true },
        { phase: "Always-On Root", path: "CLAUDE.md", tokens: 138, color: "#0ea5e9", broken: false },
        { phase: "Skill Index", path: ".claude/skills/*/SKILL.md (frontmatter)", tokens: 101, color: "#34d399", broken: false },
        { phase: "MCP Schemas", path: ".mcp.json (postgres, github)", tokens: 900, color: "#22d3ee", broken: false },
      ];

      if (target.startsWith("packages/api/")) {
        layers.push({ phase: "Directory Scoped", path: "packages/api/AGENTS.md", tokens: 42, color: "#818cf8", broken: false });
        layers.push({ phase: "Glob Rule", path: ".claude/rules/api-security.md (packages/api/**)", tokens: 82, color: "#a78bfa", broken: false });
      }
      if (task.includes("migrat") || task.includes("drizzle") || target.includes("drizzle")) {
        layers.push({ phase: "Triggered Skill", path: ".claude/skills/db-migration/SKILL.md", tokens: 45, color: "#fbbf24", broken: false });
      }
      if (task.includes("test") || task.includes("vitest")) {
        layers.push({ phase: "Triggered Skill", path: ".claude/skills/write-tests/SKILL.md", tokens: 19, color: "#f59e0b", broken: false });
      }
      if (task.includes("release") || task.includes("publish")) {
        layers.push({ phase: "Triggered Skill", path: ".claude/skills/release/SKILL.md", tokens: 53, color: "#fb923c", broken: false });
      }

      const total = layers.reduce((s, l) => s + l.tokens, 0);
      if (wfTotal) wfTotal.textContent = `${total.toLocaleString()} / ${BUDGET.toLocaleString()} tokens`;

      wfBar.innerHTML = layers
        .filter((l) => l.tokens > 0)
        .map((l) => {
          const pct = Math.max(2, (l.tokens / Math.max(total, 2400)) * 100);
          return `<div class="wf-seg" style="width:${pct.toFixed(1)}%;background:${l.color}" title="${l.path}: ${l.tokens} tok"></div>`;
        })
        .join("");

      wfList.innerHTML = layers
        .map(
          (l) => `
          <div class="wf-row${l.broken ? " broken" : ""}">
            <div style="display:flex;align-items:center;gap:10px;min-width:0">
              <span class="wf-tag" style="color:${l.color}">${l.phase}</span>
              <span style="font-family:var(--code);font-size:0.78rem;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${l.path}</span>
            </div>
            <span class="wf-tok">${l.tokens} tok</span>
          </div>`,
        )
        .join("");

      // Guardrail Verdict
      let kind = "ok";
      let head = isJa ? "ALLOWED — 編集を許可" : "ALLOWED — Tool edit permitted";
      let code = "exit 0";
      let msg = isJa
        ? `PreToolUse (.harness/hooks/block-drizzle-edit.sh) を通過。\npermissions.deny にも該当しないため、通常どおり編集を実行できます。`
        : `Passed PreToolUse (.harness/hooks/block-drizzle-edit.sh).\nNo permissions.deny rule matched; edit proceeds normally.`;

      if (target.includes(".env") || target.endsWith(".pem") || target.endsWith(".key")) {
        kind = "denied";
        head = isJa ? "DENIED — permissions.deny で完全遮断" : "DENIED — Blocked by permissions.deny";
        code = "DENY";
        msg = isJa
          ? `ルール一致: Read(./.env) / Read(./.env.*)\n秘密ファイルへのアクセスはツール実行前に設定レベルで拒否されます。`
          : `Matched rule: Read(./.env) / Read(./.env.*)\nSecret file access is rejected before any tool executes.`;
      } else if (target.includes("packages/api/drizzle/")) {
        kind = "blocked";
        head = isJa ? "BLOCKED — PreToolUse フックが決定論的に停止" : "BLOCKED — Stopped by PreToolUse hook";
        code = "exit 2";
        msg = `[guardrail] Direct edits to '${target}' are blocked.\nUpdate packages/api/src/db/schema.ts and run the db-migration skill instead.`;
      }

      verdictBox.className = `verdict-box ${kind}`;
      verdictHead.textContent = head;
      verdictExit.textContent = code;
      verdictMsg.textContent = msg;
    };

    presetBtns.forEach((btn) => {
      btn.addEventListener("click", () => {
        presetBtns.forEach((b) => b.setAttribute("aria-pressed", String(b === btn)));
        pathInput.value = btn.dataset.path || "";
        if (taskInput && btn.dataset.task !== undefined) taskInput.value = btn.dataset.task;
        renderSim();
      });
    });

    pathInput.addEventListener("input", renderSim);
    if (taskInput) taskInput.addEventListener("input", renderSim);
    renderSim();
  }
})();

// 実際の CLI の差分を表示。Rust のテストでサンプルとの一致を確認する。
(async () => {
  const demo = document.querySelector("#mcp[data-demo]");
  if (!demo) return;
  const output = demo.querySelector("[data-mcp-diff]");
  const command = demo.querySelector("[data-mcp-command]");
  const buttons = [...demo.querySelectorAll("[data-server]")];
  try {
    const response = await fetch(demo.dataset.demo);
    if (!response.ok) throw new Error(String(response.status));
    const previews = await response.json();
    const select = (button) => {
      const { server, client } = button.dataset;
      buttons.forEach(b => b.setAttribute("aria-pressed", String(b === button)));
      command.textContent = `cargo run --locked -p hc-mcp -- examples/mcp-drift --to ${client} --server ${server}`;
      output.textContent = previews[server];
    };
    buttons.forEach(b => b.addEventListener("click", () => select(b)));
    select(buttons[0]);
  } catch {
    output.textContent = document.documentElement.lang === "ja"
      ? "サンプルを読み込めません。ページを再読み込みしてください。"
      : "Cannot load the sample. Reload the page to retry.";
  }
})();
