/* 三态主题切换。auto 态必须移除 data-theme, 让 base.css 的 prefers-color-scheme 块接管。 */
(function () {
  "use strict";

  var KEY = "kblog-theme";
  var ORDER = ["auto", "light", "dark"];
  var LABEL = { auto: "跟随系统", light: "亮色", dark: "暗色" };

  var root = document.documentElement;
  var btn = document.querySelector(".theme-toggle");
  if (!btn) return;

  var mq = window.matchMedia("(prefers-color-scheme: dark)");

  function current() {
    var saved;
    try {
      saved = localStorage.getItem(KEY);
    } catch (e) {
      saved = null;
    }
    return ORDER.indexOf(saved) === -1 ? "auto" : saved;
  }

  function resolvedDark(choice) {
    if (choice === "dark") return true;
    if (choice === "light") return false;
    return mq.matches;
  }

  function paint(choice) {
    if (choice === "auto") {
      root.removeAttribute("data-theme");
    } else {
      root.setAttribute("data-theme", choice);
    }
    root.setAttribute("data-theme-choice", choice);

    btn.title = "切换主题（当前：" + LABEL[choice] + "）";

    /* 编辑器等需要 JS 感知主题的组件监听这个事件 */
    document.dispatchEvent(new CustomEvent("kblog-theme-change", {
      detail: { choice: choice, dark: resolvedDark(choice) }
    }));
  }

  btn.addEventListener("click", function () {
    var next = ORDER[(ORDER.indexOf(current()) + 1) % ORDER.length];
    paint(next);
    try {
      localStorage.setItem(KEY, next);
    } catch (e) {
      /* 无痕模式下写入被拒, 本次会话内切换仍然生效 */
    }
  });

  /* auto 态下系统主题变化时 CSS 会自动跟随, 但 JS 组件需要事件 */
  function onSystemChange() {
    if (current() === "auto") paint("auto");
  }
  if (mq.addEventListener) {
    mq.addEventListener("change", onSystemChange);
  } else if (mq.addListener) {
    mq.addListener(onSystemChange);
  }

  /* 其他标签页切换主题时本页同步, 免得开着编辑器要手动刷新 */
  window.addEventListener("storage", function (e) {
    if (e.key !== KEY && e.key !== null) return;
    paint(current());
  });

  paint(current());
})();
