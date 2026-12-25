# velors.ir static site

Plain static HTML/CSS, no build step, no JavaScript. Serve this folder as the
web root of https://velors-mc.github.io/VeloRS/ (directory indexes: `/download/` -> `download/index.html`).
Configure the host to return `404.html` for missing paths.

- English: `/`, `/download/`, `/install/`, `/plugins/`, `/benchmark/`, `/compare/`
- Persian (RTL): `/fa/`, `/fa/download/`, `/fa/install/`
- SEO: `sitemap.xml`, `robots.txt`, `llms.txt`, canonical + hreflang + Open Graph
  on every page, SoftwareApplication + FAQ structured data on the home pages.
- Downloads link to https://github.com/velors-mc/VeloRS/releases/latest (current release 0.8.5).
- Benchmark numbers come from the 2026-12-25 local benchmark report; update
  `/benchmark/` only with measured numbers, method and limitations.
