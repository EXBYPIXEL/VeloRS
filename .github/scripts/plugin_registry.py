#!/usr/bin/env python3
"""Validate a plugin-submission issue; on approval add it to the hub registry.
Never executes submitted code. Reads issue body from ISSUE_BODY env."""
import datetime, json, os, re, sys, urllib.parse

REQUIRED = ["slug","name","author","repository","version","language","category","license","description","readme_url","image_url"]
OPTIONAL = ["cover_url","download_url","tags"]
LANGS = {"Python","PHP","Go","Rust"}
CATS = {"Gameplay","UI","Admin","Example"}

def parse(body):
    m = re.search(r"```json\s*(\{.*?\})\s*```", body or "", re.S)
    if m:
        data = json.loads(m.group(1))
        if str(data.get("image_url", "")).strip() in ("", "ATTACHED_IN_ISSUE"):
            img = re.search(r"https://github\.com/user-attachments/assets/[A-Za-z0-9-]+", body or "")
            if img:
                data["image_url"] = img.group(0)
        return data
    # issue-form textarea fallback: first {...} block
    m = re.search(r"(\{[^{}]*\"name\"[^{}]*\})", body or "", re.S)
    if m:
        return json.loads(m.group(1))
    raise ValueError("no JSON manifest found in issue body")

def validate(m):
    errors = []
    for k in REQUIRED:
        if not str(m.get(k,"")).strip():
            errors.append(f"missing field: {k}")
    if m.get("language") not in LANGS:
        errors.append("language must be Python, PHP, Go or Rust")
    if m.get("category") not in CATS:
        errors.append("category must be Gameplay, UI, Admin or Example")
    if not re.fullmatch(r"[a-z0-9][a-z0-9-]{1,48}", str(m.get("slug",""))):
        errors.append("slug must be lowercase letters, digits and hyphens (it becomes the plugin page URL)")
    for field in ("repository","readme_url","image_url","cover_url","download_url"):
        value = str(m.get(field,"")).strip()
        if not value:
            continue
        u = urllib.parse.urlparse(value)
        if u.scheme != "https" or not u.netloc:
            errors.append(f"{field} must be an https URL")
    if str(m.get("image_url","")).strip() == "ATTACHED_IN_ISSUE":
        errors.append("plugin image is required: drag the image file into the issue to upload it, or set image_url")
    readme = str(m.get("readme_url",""))
    if readme and "readme" not in readme.lower():
        errors.append("readme_url must point to the plugin README (it becomes the page description)")
    if len(str(m.get("description",""))) > 300:
        errors.append("description over 300 characters")
    if len(str(m.get("name",""))) > 60:
        errors.append("name over 60 characters")
    return errors

def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "check"
    try:
        m = parse(os.environ.get("ISSUE_BODY",""))
    except Exception as e:
        print(f"FAIL: {e}"); return 1
    errors = validate(m)
    if errors:
        print("FAIL:\n" + "\n".join("- " + e for e in errors)); return 1
    print(f"OK: {m['name']} by {m['author']} ({m['language']}, {m['category']})")
    if mode == "approve":
        path = "site/plugins/registry.json"
        data = json.load(open(path)) if os.path.exists(path) else {"plugins":[]}
        entry = {k: str(m[k]).strip() for k in REQUIRED}
        entry["icon_url"] = entry.pop("image_url")
        for k in ("cover_url","download_url"):
            if str(m.get(k,"")).strip():
                entry[k] = str(m[k]).strip()
        entry.setdefault("cover_url", entry["icon_url"])
        entry["screenshots"] = [entry["cover_url"]]
        tags = m.get("tags", [])
        entry["tags"] = [str(t).strip() for t in tags if str(t).strip()] if isinstance(tags, list) else []
        entry["updated"] = datetime.date.today().isoformat()
        entry["status"] = "reviewed"
        data["plugins"] = [p for p in data["plugins"] if p.get("slug","") != entry["slug"] and p.get("name","").lower() != entry["name"].lower()]
        data["plugins"].append(entry)
        data["plugins"].sort(key=lambda p: p["name"].lower())
        json.dump(data, open(path,"w"), indent=2)
        print("registry updated:", path)
    return 0

if __name__ == "__main__":
    sys.exit(main())
