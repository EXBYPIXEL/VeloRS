(function () {
  "use strict";
  var header = document.getElementById("siteHeader");
  if (!header) return;
  var btn = header.querySelector(".hdr-menu-btn");
  var panel = header.querySelector(".hdr-panel");
  var icons = header.querySelectorAll(".hdr-cycle .ic");
  var reduced = window.matchMedia("(prefers-reduced-motion: reduce)");

  /* Floating state: flush at top, detached rounded pill after scroll */
  var ticking = false;
  function onScroll() {
    if (ticking) return;
    ticking = true;
    requestAnimationFrame(function () {
      header.classList.toggle("is-scrolled", window.scrollY > 24);
      ticking = false;
    });
  }
  window.addEventListener("scroll", onScroll, { passive: true });
  onScroll();

  /* Cycling icons on the menu button */
  var idx = 0, timer = null;
  function cycle() {
    if (!icons.length) return;
    icons[idx].classList.remove("is-on");
    idx = (idx + 1) % icons.length;
    icons[idx].classList.add("is-on");
  }
  function startCycle() {
    if (timer || reduced.matches || icons.length < 2) return;
    timer = setInterval(cycle, 1600);
  }
  function stopCycle() {
    if (timer) { clearInterval(timer); timer = null; }
  }
  if (icons.length) icons[0].classList.add("is-on");
  startCycle();
  document.addEventListener("visibilitychange", function () {
    if (document.hidden) stopCycle(); else startCycle();
  });
  if (reduced.addEventListener) reduced.addEventListener("change", function () {
    if (reduced.matches) stopCycle(); else startCycle();
  });

  /* Expand / collapse the section panel */
  function setOpen(open) {
    header.classList.toggle("is-open", open);
    if (btn) btn.setAttribute("aria-expanded", open ? "true" : "false");
    if (panel) panel.setAttribute("aria-hidden", open ? "false" : "true");
    if (open) stopCycle(); else startCycle();
  }
  if (btn && panel) {
    btn.addEventListener("click", function () {
      setOpen(!header.classList.contains("is-open"));
    });
    panel.addEventListener("click", function (e) {
      if (e.target.closest("a")) setOpen(false);
    });
    document.addEventListener("click", function (e) {
      if (header.classList.contains("is-open") && !header.contains(e.target)) setOpen(false);
    });
    document.addEventListener("keydown", function (e) {
      if (e.key === "Escape" && header.classList.contains("is-open")) {
        setOpen(false);
        btn.focus();
      }
    });
  }
})();
