#!/usr/bin/env python3
"""Generate one SEO page per plugin from site/plugins/registry.json.

Owner settings live in the registry entry: slug, icon_url/cover_url (the
uploaded plugin image), readme_url (loaded live by the page and snapshotted
here for SEO/no-JS), repository/download_url, version, tags. Never executes
plugin code; README markdown is rendered with raw HTML escaped.
"""
import html, json, os, re, sys, urllib.parse, urllib.request
from pathlib import Path

ROOT = Path(os.environ.get("REPO_ROOT", ".")).resolve()
SITE = Path(os.environ.get("SITE_DIR", ROOT / "site")).resolve()
BASE = "https://velors-mc.github.io/VeloRS"
REQUIRED = ["slug","name","author","description","category","language","version",
            "license","repository","readme_url","icon_url","status"]

def esc(s): return html.escape(str(s), quote=True)

def download_btn(p, cls, label):
    """Direct ready-to-install .zip download on the page (no GitHub trip).
    Falls back to the repository link when no package file list is registered."""
    pkg = p.get("package") or {}
    if pkg.get("files") and pkg.get("base"):
        d = {"name": p["name"], "version": p["version"],
             "folder": pkg.get("folder") or p["slug"],
             "base": pkg["base"], "files": pkg["files"]}
        if pkg.get("optional"): d["optional"] = pkg["optional"]
        return (f'<button type="button" id="download" class="{cls}" '
                f'data-plugin-download="{esc(json.dumps(d))}">{label}</button>')
    return f'<a class="{cls}" href="{esc(p.get("download_url") or p["repository"])}" rel="noopener">{label}</a>'

def raw_url(u):
    u = str(u).strip()
    m = re.match(r"https://github\.com/([^/]+)/([^/]+)/blob/(.+)", u)
    return f"https://raw.githubusercontent.com/{m.group(1)}/{m.group(2)}/{m.group(3)}" if m else u

def resolve(u, base):
    u = str(u).strip()
    if u.startswith(("https://", "http://")): return u
    return urllib.parse.urljoin(base, u)

def inline(s, base):
    s = esc(s)
    codes = []
    def code(m):
        codes.append(m.group(1)); return f"\x00{len(codes)-1}\x00"
    s = re.sub(r"`([^`]+)`", code, s)
    s = re.sub(r"!\[([^\]]*)\]\(([^)\s]+)\)",
               lambda m: f'<img src="{esc(resolve(html.unescape(m.group(2)), base))}" alt="{m.group(1)}" loading="lazy">', s)
    s = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)",
               lambda m: f'<a href="{esc(resolve(html.unescape(m.group(2)), base))}" rel="noopener">{m.group(1)}</a>', s)
    s = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", s)
    s = re.sub(r"(?<!\*)\*([^*\n]+)\*(?!\*)", r"<em>\1</em>", s)
    for i, c in enumerate(codes):
        s = s.replace(f"\x00{i}\x00", f"<code>{c}</code>")
    return s

def md_to_html(md, base):
    lines = md.replace("\r\n", "\n").split("\n")
    out, i, para = [], 0, []
    def flush():
        if para: out.append("<p>" + inline(" ".join(para), base) + "</p>"); para.clear()
    while i < len(lines):
        line = lines[i]
        if line.startswith("```"):
            flush(); buf = []; i += 1
            while i < len(lines) and not lines[i].startswith("```"):
                buf.append(lines[i]); i += 1
            out.append("<pre><code>" + esc("\n".join(buf)) + "</code></pre>"); i += 1; continue
        m = re.match(r"(#{1,6})\s+(.*)", line)
        if m:
            flush(); lvl = min(len(m.group(1)) + 1, 6)
            out.append(f"<h{lvl}>{inline(m.group(2), base)}</h{lvl}>"); i += 1; continue
        if re.match(r"\s*([-*_])(\s*\1){2,}\s*$", line):
            flush(); out.append("<hr>"); i += 1; continue
        if "|" in line and i + 1 < len(lines) and re.match(r"\s*\|?[\s:|-]+\|?\s*$", lines[i+1]):
            flush()
            cells = lambda r: [c.strip() for c in r.strip().strip("|").split("|")]
            head = cells(line); i += 2; rows = []
            while i < len(lines) and "|" in lines[i] and lines[i].strip():
                rows.append(cells(lines[i])); i += 1
            t = ['<div class="tblwrap"><table><tr>'] + [f"<th>{inline(c, base)}</th>" for c in head] + ["</tr>"]
            for r in rows:
                t.append("<tr>" + "".join(f"<td>{inline(c, base)}</td>" for c in r) + "</tr>")
            t.append("</table></div>"); out.append("".join(t)); continue
        if re.match(r"\s*[-*+]\s+", line) or re.match(r"\s*\d+[.)]\s+", line):
            flush(); ordered = bool(re.match(r"\s*\d+[.)]\s+", line)); items = []
            pat = r"\s*\d+[.)]\s+" if ordered else r"\s*[-*+]\s+"
            while i < len(lines) and re.match(pat, lines[i]):
                items.append(re.sub(pat, "", lines[i])); i += 1
                while i < len(lines) and lines[i].startswith(("  ", "\t")) and lines[i].strip():
                    items[-1] += " " + lines[i].strip(); i += 1
            tag = "ol" if ordered else "ul"
            out.append(f"<{tag}>" + "".join(f"<li>{inline(x, base)}</li>" for x in items) + f"</{tag}>"); continue
        if line.startswith(">"):
            flush(); out.append(f"<blockquote>{inline(line.lstrip('> '), base)}</blockquote>"); i += 1; continue
        if not line.strip():
            flush(); i += 1; continue
        para.append(line.strip()); i += 1
    flush()
    return "\n".join(out)

def fetch_readme(p):
    url = raw_url(p["readme_url"])
    try:
        req = urllib.request.Request(url, headers={"User-Agent": "velors-plugin-store"})
        with urllib.request.urlopen(req, timeout=20) as r:
            return r.read(512_000).decode("utf-8", "replace"), url
    except Exception as e:
        print(f"warn: README fetch failed for {p['slug']}: {e}", file=sys.stderr)
        return f"# {p['name']}\n\n{p['description']}\n", url

def validate(plugins):
    seen, errors = set(), []
    for p in plugins:
        for k in REQUIRED:
            if not str(p.get(k, "")).strip(): errors.append(f"{p.get('name','?')}: missing {k}")
        slug = str(p.get("slug", ""))
        if not re.fullmatch(r"[a-z0-9][a-z0-9-]{1,48}", slug): errors.append(f"bad slug: {slug}")
        if slug in seen: errors.append(f"duplicate slug: {slug}")
        seen.add(slug)
        for k in ("repository", "readme_url", "icon_url"):
            u = urllib.parse.urlparse(str(p.get(k, "")))
            if u.scheme != "https" or not u.netloc: errors.append(f"{slug}: {k} must be https")
    return errors

def main():
    registry_path = SITE / "plugins" / "registry.json"
    data = json.loads(registry_path.read_text())
    plugins = data["plugins"]
    errors = validate(plugins)
    if errors:
        print("FAIL:\n" + "\n".join("- " + e for e in errors)); return 1
    index_path = SITE / "plugins" / "index.html"
    index = index_path.read_text()
    header = index.split("<main", 1)[0].split("<body>", 1)[1]
    footer = "</main>" + index.split("</main>", 1)[1].split("<script src=", 1)[0]
    def adjust(s): return s.replace('href="../', 'href="../../').replace('src="../', 'src="../../').replace(' aria-current="page"', "")
    header, footer = adjust(header), adjust(footer)

    cards, items = [], []
    for p in plugins:
        slug, url = p["slug"], f"{BASE}/plugins/{p['slug']}/"
        cover = p.get("cover_url") or p["icon_url"]
        readme_md, readme_raw = fetch_readme(p)
        readme_html = md_to_html(readme_md, readme_raw)
        title = f"{p['name']} — velors Plugin for Minecraft Bedrock Servers"
        desc = (f"{p['description']} {p['name']} is a {p['language']} plugin for the velors "
                f"Minecraft Bedrock server, by {p['author']}.")[:300]
        ld = {"@context": "https://schema.org", "@graph": [
            {"@type": "SoftwareApplication", "name": p["name"], "description": p["description"],
             "url": url, "image": cover, "applicationCategory": "GameApplication",
             "operatingSystem": "Android, Windows, Linux", "softwareVersion": p["version"],
             "author": {"@type": "Person", "name": p["author"]},
             "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"},
             "downloadUrl": p.get("download_url") or p["repository"]},
            {"@type": "BreadcrumbList", "itemListElement": [
                {"@type": "ListItem", "position": 1, "name": "velors", "item": BASE + "/"},
                {"@type": "ListItem", "position": 2, "name": "Plugin Store", "item": BASE + "/plugins/"},
                {"@type": "ListItem", "position": 3, "name": p["name"], "item": url}]}]}
        tags = "".join(f'<span class="tag">{esc(t)}</span>' for t in p.get("tags", []))
        shots = "".join(f'<img src="{esc(s)}" alt="{esc(p["name"])} screenshot" loading="lazy">'
                        for s in p.get("screenshots", []))
        related = "".join(
            f'<li><a href="../{q["slug"]}/">{esc(q["name"])}</a> — {esc(q["description"])}</li>'
            for q in plugins if q["slug"] != slug)
        page = f"""<!DOCTYPE html>
<html lang="en" dir="ltr">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{esc(title)}</title>
<meta name="description" content="{esc(desc)}">
<meta name="keywords" content="{esc(p['name'])}, velors plugin, Minecraft Bedrock plugin, Bedrock server plugin, {esc(p['language'])} plugin, {esc(', '.join(p.get('tags', [])))}">
<meta name="robots" content="index, follow, max-image-preview:large">
<meta name="author" content="{esc(p['author'])}">
<meta name="theme-color" content="#0a0d12">
<link rel="canonical" href="{url}">
<link rel="alternate" hreflang="en" href="{url}">
<link rel="alternate" hreflang="x-default" href="{url}">
<meta property="og:type" content="website">
<meta property="og:site_name" content="velors Plugin Store">
<meta property="og:title" content="{esc(title)}">
<meta property="og:description" content="{esc(desc)}">
<meta property="og:url" content="{url}">
<meta property="og:image" content="{esc(cover)}">
<meta property="og:image:alt" content="{esc(p['name'])} plugin for velors">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="{esc(title)}">
<meta name="twitter:description" content="{esc(desc)}">
<meta name="twitter:image" content="{esc(cover)}">
<link rel="icon" type="image/png" href="../../assets/favicon.png">
<link rel="manifest" href="../../site.webmanifest">
<link rel="preload" href="../../assets/fonts/minecraft-five-bold.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="../../assets/style.css?v=dl26-20251226">
<script type="application/ld+json">{json.dumps(ld, ensure_ascii=False)}</script>
</head>
<body>{header}<main class="page"><div class="wrap">
<nav class="crumbs" aria-label="Breadcrumb"><a href="../../">velors</a> / <a href="../">Plugin Store</a> / <span>{esc(p['name'])}</span></nav>
<section class="plugin-hero">
<img class="plugin-cover" src="{esc(cover)}" alt="{esc(p['name'])} cover image" width="1024" height="1024">
<div class="plugin-hero-txt">
<img class="plugin-icon" src="{esc(p['icon_url'])}" alt="{esc(p['name'])} icon" width="96" height="96">
<h1>{esc(p['name'])}</h1>
<p class="lead">{esc(p['description'])}</p>
<div class="tags"><span class="tag">{esc(p['category'])}</span><span class="tag purple">{esc(p['language'])}</span><span class="tag">v{esc(p['version'])}</span><span class="tag">{esc(p['status'].title())}</span>{tags}</div>
<div class="btns" style="justify-content:flex-start">
{download_btn(p, "btn primary", '<svg class="ic" aria-hidden="true" focusable="false"><use href="#px-download"></use></svg>Download ' + esc(p['name']))}
<a class="btn" href="{esc(p['repository'])}" rel="noopener"><svg class="ic" aria-hidden="true" focusable="false"><use href="#px-github"></use></svg>Source</a>
<a class="btn" href="../../docs/"><svg class="ic" aria-hidden="true" focusable="false"><use href="#px-book-open"></use></svg>Plugin API docs</a>
</div>
</div>
</section>
<div class="plugin-layout">
<article class="readme" id="plugin-readme" data-readme-url="{esc(readme_raw)}">
{readme_html}
</article>
<aside class="plugin-side">
<h2>Plugin info</h2>
<dl>
<dt>Author</dt><dd>{esc(p['author'])}</dd>
<dt>Version</dt><dd>{esc(p['version'])}</dd>
<dt>Language</dt><dd>{esc(p['language'])}</dd>
<dt>Category</dt><dd>{esc(p['category'])}</dd>
<dt>License</dt><dd>{esc(p['license'])}</dd>
<dt>Updated</dt><dd>{esc(p.get('updated', ''))}</dd>
<dt>Status</dt><dd>{esc(p['status'].title())}</dd>
</dl>
<h2>Screenshots</h2>
<div class="plugin-shots">{shots}</div>
<h2>More plugins</h2>
<ul>{related}</ul>
<p class="mut small">Description loads live from the plugin owner's README; the text above is also indexed for search.</p>
</aside>
</div>
</div>{footer}<script src="../../assets/header.js?v=dl26-20251226" defer></script>
<script src="../../assets/plugin-page.js?v=dl26-20251226" defer></script>
<script src="../../assets/plugin-download.js?v=dl26-20251226" defer></script></body>
</html>
"""
        out = SITE / "plugins" / slug / "index.html"
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(page)
        card_cover = cover[len(BASE + "/plugins/"):] if cover.startswith(BASE + "/plugins/") else cover
        cards.append(f'''<article class="card plugin-card" data-name="{esc(p['name'].lower())}" data-category="{esc(p['category'])}">
<a class="plugin-card-img" href="{slug}/"><img src="{esc(card_cover)}" alt="{esc(p['name'])} cover image" loading="lazy" width="1024" height="1024"></a><div class="plugin-card-body">
<h3><a href="{slug}/">{esc(p['name'])}</a></h3><p>{esc(p['description'])}</p>
<div class="tags"><span class="tag">{esc(p['category'])}</span><span class="tag purple">{esc(p['language'])}</span><span class="tag">v{esc(p['version'])}</span><span class="tag">{esc(p['status'].title())}</span></div>
<p class="plugin-meta">by {esc(p['author'])} · <a href="{slug}/">Plugin page</a> · <a href="{esc(p['repository'])}" rel="noopener">Source</a></p><div class="plugin-card-actions"><a class="btn store" href="{slug}/#download"><svg class="ic" aria-hidden="true" focusable="false"><use href="#px-download"></use></svg>Download</a><a class="btn" href="{slug}/"><svg class="ic" aria-hidden="true" focusable="false"><use href="#px-package"></use></svg>View plugin</a></div></div></article>''')
        items.append({"@type": "ListItem", "position": len(items) + 1, "url": url,
                      "item": {"@type": "SoftwareApplication", "name": p["name"],
                               "description": p["description"], "url": url, "image": cover,
                               "applicationCategory": "GameApplication",
                               "operatingSystem": "Android, Windows, Linux",
                               "softwareVersion": p["version"],
                               "author": {"@type": "Person", "name": p["author"]},
                               "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"}}})
        print("generated", out.relative_to(SITE))

    if "<!-- plugin-cards:start -->" in index:
        index = re.sub(r"<!-- plugin-cards:start -->.*?<!-- plugin-cards:end -->",
                       "<!-- plugin-cards:start -->\n" + "\n".join(cards) + "\n<!-- plugin-cards:end -->",
                       index, flags=re.S)
    itemlist = {"@context": "https://schema.org", "@type": "ItemList",
                "name": "velors Plugin Store", "description": "Reviewed Minecraft Bedrock server plugins for velors, each with its own page",
                "url": BASE + "/plugins/", "numberOfItems": len(items), "itemListElement": items}
    index = re.sub(r'<script type="application/ld\+json" id="plugin-itemlist">.*?</script>',
                   '<script type="application/ld+json" id="plugin-itemlist">' + json.dumps(itemlist, ensure_ascii=False) + "</script>",
                   index, flags=re.S)
    index_path.write_text(index)

    sitemap_path = SITE / "sitemap.xml"
    if sitemap_path.exists():
        sm = sitemap_path.read_text()
        sm = re.sub(r"\s*<url>\s*<loc>https://velors-mc\.github\.io/VeloRS/plugins/[^<]+</loc>.*?</url>", "", sm, flags=re.S)
        entries = "".join(
            f"\n <url>\n  <loc>{BASE}/plugins/{p['slug']}/</loc>\n  <lastmod>{esc(p.get('updated','2026-12-25'))}</lastmod>\n"
            f"  <changefreq>weekly</changefreq>\n  <priority>0.85</priority>\n </url>" for p in plugins)
        sitemap_path.write_text(sm.replace("</urlset>", entries + "\n</urlset>"))

    llms_path = SITE / "llms.txt"
    if llms_path.exists():
        llms = llms_path.read_text()
        section = ("## Plugin Store pages\n\n" + "\n".join(
            f"- [{p['name']}]({BASE}/plugins/{p['slug']}/): {p['description']} "
            f"({p['language']}, {p['category']}, by {p['author']}, v{p['version']})" for p in plugins) + "\n")
        if "<!-- plugin-pages:start -->" in llms:
            llms = re.sub(r"<!-- plugin-pages:start -->.*?<!-- plugin-pages:end -->",
                          "<!-- plugin-pages:start -->\n" + section + "<!-- plugin-pages:end -->", llms, flags=re.S)
        else:
            llms = llms.rstrip() + "\n\n<!-- plugin-pages:start -->\n" + section + "<!-- plugin-pages:end -->\n"
        llms_path.write_text(llms)
    print(f"OK: {len(plugins)} plugin pages")
    return 0

if __name__ == "__main__":
    sys.exit(main())
