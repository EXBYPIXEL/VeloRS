#!/usr/bin/env python3
"""Validate a plugin-submission issue; on approval add it to the hub registry.
Never executes submitted code. Reads issue body from ISSUE_BODY env."""
import json, os, re, sys, urllib.parse

REQUIRED = ["name","author","repository","version","language","category","license","description"]
LANGS = {"Python","PHP","Go","Rust"}
CATS = {"Gameplay","UI","Admin","Example"}

def parse(body):
    m = re.search(r"```json\s*(\{.*?\})\s*```", body or "", re.S)
    if m:
        return json.loads(m.group(1))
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
    u = urllib.parse.urlparse(str(m.get("repository","")))
    if u.scheme != "https" or not u.netloc:
        errors.append("repository must be an https URL")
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
        entry["status"] = "reviewed"
        data["plugins"] = [p for p in data["plugins"] if p.get("name","").lower() != entry["name"].lower()]
        data["plugins"].append(entry)
        data["plugins"].sort(key=lambda p: p["name"].lower())
        json.dump(data, open(path,"w"), indent=2)
        print("registry updated:", path)
    return 0

if __name__ == "__main__":
    sys.exit(main())
