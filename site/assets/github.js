/* Live GitHub status for velors — public API, cached 10 min, graceful fallback. */
(function () {
  var panels = document.querySelectorAll("[data-gh-live]");
  if (!panels.length) return;
  var REPO = "EXBYPIXEL/VeloRS";
  var API = "https://api.github.com/repos/" + REPO;
  var KEY = "velors-gh-live-v1";

  function fmt(n) {
    if (n == null || isNaN(n)) return "—";
    if (n >= 1000) return (n / 1000).toFixed(n >= 10000 ? 0 : 1).replace(/\.0$/, "") + "k";
    return String(n);
  }
  function ago(iso, fa) {
    var s = Math.max(0, (Date.now() - new Date(iso).getTime()) / 1000);
    var u = fa
      ? [[31536000, "سال"], [2592000, "ماه"], [86400, "روز"], [3600, "ساعت"], [60, "دقیقه"]]
      : [[31536000, "y"], [2592000, "mo"], [86400, "d"], [3600, "h"], [60, "m"]];
    for (var i = 0; i < u.length; i++) {
      if (s >= u[i][0]) {
        var v = Math.floor(s / u[i][0]);
        return fa ? v + " " + u[i][1] + " پیش" : v + u[i][1] + " ago";
      }
    }
    return fa ? "همین حالا" : "just now";
  }
  function countUp(el, target) {
    if (target == null || isNaN(target)) return;
    var start = parseInt(el.getAttribute("data-gh-fallback") || "0", 10) || 0;
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches || start === target) {
      el.textContent = fmt(target); return;
    }
    var t0 = performance.now(), dur = 700;
    (function step(t) {
      var p = Math.min(1, (t - t0) / dur);
      var e = 1 - Math.pow(1 - p, 3);
      el.textContent = fmt(Math.round(start + (target - start) * e));
      if (p < 1) requestAnimationFrame(step);
    })(t0);
  }
  function set(panel, name, value) {
    panel.querySelectorAll('[data-gh="' + name + '"]').forEach(function (el) {
      if (typeof value === "number") countUp(el, value);
      else el.textContent = value;
    });
  }
  function apply(d) {
    panels.forEach(function (panel) {
      var fa = panel.getAttribute("data-gh-lang") === "fa";
      set(panel, "stars", d.stars);
      set(panel, "forks", d.forks);
      set(panel, "issues", d.issues);
      set(panel, "contributors", d.contributors);
      set(panel, "downloads", d.downloads);
      if (d.release) set(panel, "release", d.release);
      if (d.pushed) set(panel, "pushed", ago(d.pushed, fa));
      if (d.releaseDate) set(panel, "release-date", ago(d.releaseDate, fa));
      var ci = panel.querySelector('[data-gh="ci"]');
      if (ci && d.ci) {
        ci.textContent = d.ci;
        var dot = panel.querySelector(".gh-ci-dot");
        if (dot) dot.className = "gh-ci-dot " + (d.ciOk ? "ok" : "bad");
      }
      var av = panel.querySelector("[data-gh-avatars]");
      if (av && d.avatars && d.avatars.length) {
        av.innerHTML = "";
        d.avatars.slice(0, 6).forEach(function (a) {
          var img = document.createElement("img");
          img.src = a.avatar + "&s=48"; img.alt = a.login; img.title = a.login;
          img.width = 24; img.height = 24; img.loading = "lazy";
          av.appendChild(img);
        });
      }
      panel.classList.add("is-live");
      var upd = panel.querySelector('[data-gh="updated"]');
      if (upd) upd.textContent = fa ? "زنده از گیت‌هاب" : "Live from GitHub";
    });
  }
  function get(url) {
    return fetch(url, { headers: { Accept: "application/vnd.github+json" } })
      .then(function (r) { if (!r.ok) throw new Error(r.status); return r.json(); });
  }
  try {
    var cached = JSON.parse(sessionStorage.getItem(KEY) || "null");
    if (cached && Date.now() - cached.at < 600000) { apply(cached.data); return; }
  } catch (e) { /* ignore */ }

  Promise.allSettled([
    get(API),
    get(API + "/releases/latest"),
    get(API + "/contributors?per_page=100"),
    get(API + "/actions/runs?branch=main&per_page=1")
  ]).then(function (res) {
    var repo = res[0].status === "fulfilled" ? res[0].value : null;
    if (!repo) return; /* keep baked fallback */
    var rel = res[1].status === "fulfilled" ? res[1].value : null;
    var contrib = res[2].status === "fulfilled" ? res[2].value : null;
    var runs = res[3].status === "fulfilled" ? res[3].value : null;
    var run = runs && runs.workflow_runs && runs.workflow_runs[0];
    var d = {
      stars: repo.stargazers_count,
      forks: repo.forks_count,
      issues: repo.open_issues_count,
      pushed: repo.pushed_at,
      release: rel ? rel.tag_name : null,
      releaseDate: rel ? rel.published_at : null,
      downloads: rel ? rel.assets.reduce(function (s, a) { return s + a.download_count; }, 0) : null,
      contributors: Array.isArray(contrib) ? contrib.length : null,
      avatars: Array.isArray(contrib)
        ? contrib.filter(function (c) { return c.type === "User"; })
            .map(function (c) { return { login: c.login, avatar: c.avatar_url }; })
        : null,
      ci: run ? (run.status === "completed" ? run.conclusion : run.status) : null,
      ciOk: run ? run.conclusion === "success" : false
    };
    apply(d);
    try { sessionStorage.setItem(KEY, JSON.stringify({ at: Date.now(), data: d })); } catch (e) { /* ignore */ }
  }).catch(function () { /* fallback stays */ });
})();
