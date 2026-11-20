/* 顶栏折叠菜单。断点只在 nav.css, 这里靠汉堡按钮是否显示倒推折叠态, 免得数字写两处。 */
(function () {
  "use strict";

  var header = document.querySelector(".site-header");
  var btn = document.querySelector(".menu-toggle");
  var nav = document.querySelector(".nav-collapse");
  if (!header || !btn || !nav) return;

  function isOpen() {
    return header.classList.contains("menu-open");
  }

  function setOpen(open) {
    if (open === isOpen()) return;
    header.classList.toggle("menu-open", open);
    btn.title = open ? "关闭菜单" : "打开菜单";
  }

  btn.addEventListener("click", function () {
    setOpen(!isOpen());
  });

  /* 主题按钮这种同层控件也算外点 */
  document.addEventListener("click", function (e) {
    var t = e.target;
    if (btn.contains(t) || nav.contains(t)) return;
    setOpen(false);
  });

  document.addEventListener("focusin", function (e) {
    if (!header.contains(e.target)) setOpen(false);
  });

  nav.addEventListener("click", function (e) {
    if (e.target.closest("a")) setOpen(false);
  });

  document.addEventListener("keydown", function (e) {
    if (e.key !== "Escape" || !isOpen()) return;
    setOpen(false);
    btn.focus();
  });

  /* 转屏或拉宽窗口后掉出折叠断点, 否则展开态会挂在桌面布局上 */
  window.addEventListener("resize", function () {
    if (isOpen() && getComputedStyle(btn).display === "none") setOpen(false);
  });
})();
