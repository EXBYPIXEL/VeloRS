(function () {
  "use strict";
  var header = document.getElementById("siteHeader");
  if (!header) return;
  var btn = header.querySelector(".hdr-menu-btn");
  var panel = header.querySelector(".hdr-panel");
  var icons = header.querySelectorAll(".hdr-cycle .ic");
  var reduced = window.matchMedia("(prefers-reduced-motion: reduce)");

  /* Liquid glass refraction (Chromium enhancement, frosted fallback) */
  if (window.CSS && CSS.supports && CSS.supports("backdrop-filter", "url(#velors-liquid)")) {
    var svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("width", "0"); svg.setAttribute("height", "0");
    svg.setAttribute("aria-hidden", "true");
    svg.style.position = "absolute";
    svg.innerHTML = '<filter id="velors-liquid" x="-5%" y="-5%" width="110%" height="110%">' +
      '<feTurbulence type="fractalNoise" baseFrequency="0.008 0.014" numOctaves="2" seed="7" result="noise"/>' +
      '<feGaussianBlur in="noise" stdDeviation="2" result="soft"/>' +
      '<feDisplacementMap in="SourceGraphic" in2="soft" scale="26" xChannelSelector="R" yChannelSelector="G"/>' +
      "</filter>";
    document.body.appendChild(svg);
    document.documentElement.classList.add("has-refraction");
  }

  /* Soft scrim behind the open panel */
  var scrim = document.createElement("div");
  scrim.className = "hdr-scrim";
  scrim.setAttribute("aria-hidden", "true");
  header.appendChild(scrim);
  scrim.addEventListener("click", function () { setOpen(false); });

  /* Floating state: flush at top, peels off into a rounded pill */
  var ticking = false, wasScrolled = false;
  function onScroll() {
    if (ticking) return;
    ticking = true;
    requestAnimationFrame(function () {
      var scrolled = window.scrollY > 24;
      if (scrolled !== wasScrolled && !reduced.matches) {
        header.classList.remove("is-detaching", "is-attaching");
        void header.offsetWidth;
        header.classList.add(scrolled ? "is-detaching" : "is-attaching");
        setTimeout(function () {
          header.classList.remove("is-detaching", "is-attaching");
        }, 760);
      }
      wasScrolled = scrolled;
      header.classList.toggle("is-scrolled", scrolled);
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
