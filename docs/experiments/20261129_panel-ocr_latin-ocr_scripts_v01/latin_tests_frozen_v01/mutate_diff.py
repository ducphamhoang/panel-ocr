# Same probes as mutate.py, but run only the opt-in real-map differential (release build).
import subprocess, sys, re, importlib.util
REPO, MAPS, OUT = sys.argv[1:4]; ids = set(sys.argv[4:])
spec = importlib.util.spec_from_file_location("m", __file__.replace("mutate_diff.py", "mutate.py"))
src = open(__file__.replace("mutate_diff.py", "mutate.py")).read()
M = eval(src[src.index("M = [") + 4: src.index("\n]\n") + 2])
L = REPO + "/crates/pc-ocr/src/latin/"; res = []
for name, f, a, b in M:
    if name.split()[0] not in ids: continue
    p = L + f; orig = open(p).read(); new = orig
    for x, y in (list(zip(a, b)) if isinstance(a, list) else [(a, b)]):
        assert x in new; new = new.replace(x, y, 1)
    open(p, "w").write(new)
    try:
        r = subprocess.run(["cargo", "test", "-q", "--release", "-p", "pc-ocr", "--test", "lo2_latin_lines", "--",
                            "--ignored", "--nocapture"], cwd=REPO, capture_output=True, text=True, env={**__import__("os").environ, "PANEL_OCR_LATIN_DB_MAPS": MAPS})
        out = r.stdout + r.stderr
        summary = [l for l in out.splitlines() if l.startswith("real-map differential") or l.startswith("test result")]
    finally:
        open(p, "w").write(orig)
    line = f"{name}\n   " + "\n   ".join(summary); print(line, flush=True); res.append(line)
open(OUT, "w").write("\n".join(res) + "\n")
