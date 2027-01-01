#!/usr/bin/env python3
"""Version numbers of the three DLLs and the launcher, across every branch. Python 3.8+, only git needed.

  versions.py                      numbers in use, the next free ones, and clashes (exit 1 if there are any)
  versions.py take mod host        give this branch the next free numbers: edits Cargo.toml and Cargo.lock,
                                   commits, pushes and looks again, so that no other branch has the same one
  versions.py release              is this tree ready to be tagged? (numbers, locks, README, release notes)
  versions.py zip FILE.zip         is this release zip whole, and built from this tree?

Crates: mod (vivr), host (vivr_host), hud (vivr_hud), launcher.
A number that only exists on someone's disk cannot be seen from here: pass it with --used mod=0.9.250.
A clash is the same number on two branches with different code, neither of them made from the other.
"""
import argparse, hashlib, re, subprocess, sys, zipfile
from pathlib import Path

if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
CRATES = {"mod": ("vivr", "vivr"), "host": ("vivr_host", "vivr_host"),
          "hud": ("vivr_hud", "vivr_hud"), "launcher": ("launcher", "gta6-vr-launcher")}
MAIN = "refs/remotes/origin/main"
VERSION = re.compile(r'^version\s*=\s*"([^"]+)"', re.M)


def git(*args, ok=False):
    r = subprocess.run(["git", *args], capture_output=True, text=True, encoding="utf-8", errors="replace")
    if r.returncode and not ok:
        sys.exit(f"git {' '.join(args)}: {r.stderr.strip()}")
    return r.stdout.strip() if not r.returncode else None


def num(v):
    m = re.match(r"(\d+)\.(\d+)\.(\d+)", v)
    return tuple(map(int, m.groups())) if m else (0, 0, 0)


def text(n):
    return ".".join(map(str, n))


def scan(fetch):
    """{crate: [(number, full version, ref, tree of its folder)]} for main and every branch not in it, here and on origin."""
    if fetch:
        git("fetch", "-q", "--prune", "origin", "+refs/heads/*:refs/remotes/origin/*")
    refs = [MAIN] + git("for-each-ref", "--no-merged", MAIN, "--format=%(refname)", "refs/heads", "refs/remotes/origin").splitlines()
    out = {c: [] for c in CRATES}
    for ref in refs:
        if ref.endswith("/HEAD"):
            continue
        for c, (folder, _) in CRATES.items():
            m = VERSION.search(git("show", f"{ref}:{folder}/Cargo.toml", ok=True) or "")
            if m:
                out[c].append((num(m[1]), m[1], ref, git("rev-parse", f"{ref}:{folder}")))
    return out


def related(a, b):
    return any(subprocess.run(["git", "merge-base", "--is-ancestor", x, y], capture_output=True).returncode == 0
               for x, y in ((a, b), (b, a)))


def clashes(found):
    """The same new number (above main's) on two branches with different code."""
    out = []
    for c, rows in found.items():
        rows = [r for r in rows if r[0] > rows[0][0]]
        for i, (n, v, ref, tree) in enumerate(rows):
            for n2, _, ref2, tree2 in rows[i + 1:]:
                if n == n2 and tree != tree2 and not related(ref, ref2):
                    out.append((c, text(n), ref, ref2))
    return out


def unnumbered(found):
    """Branches that change a crate and still carry the number it had where they left main."""
    out = []
    for c, rows in found.items():
        folder = CRATES[c][0]
        for _, v, ref, tree in rows[1:]:
            base = git("merge-base", MAIN, ref, ok=True)
            m = base and VERSION.search(git("show", f"{base}:{folder}/Cargo.toml", ok=True) or "")
            if m and m[1] == v and git("rev-parse", f"{base}:{folder}") != tree:
                out.append((c, v, ref))
    return out


def next_free(found, used):
    return {c: (lambda t: (t[0], t[1], t[2] + 1))(max([r[0] for r in rows] + [used.get(c, (0, 0, 0))]))
            for c, rows in found.items()}


def short(ref):
    return ref.replace("refs/remotes/", "").replace("refs/heads/", "here:")


def show(found, used):
    free = next_free(found, used)
    main = {c: rows[0][1] for c, rows in found.items()}
    for c, rows in found.items():
        print(f"\n{c}: main {main[c]}, next free {text(free[c])}")
        seen = {}
        for n, v, ref, _ in rows:
            if n > num(main[c]):
                seen.setdefault((n, v), []).append(short(ref))
        for (_, v), refs in sorted(seen.items(), reverse=True):
            print(f"  {v:14} {', '.join(refs)}")
    bad = clashes(found)
    print()
    for c, v, ref in unnumbered(found):
        print(f"no number yet: {short(ref)} changes the {c} and still says {v}")
    for c, v, a, b in bad:
        print(f"CLASH {c} {v}: different code in {short(a)} and {short(b)}")
    print("No clashes." if not bad else "Whoever has not been installed or released yet takes a new number.")
    return bad


def set_version(crate, new):
    folder, package = CRATES[crate]
    toml, lock = Path(folder, "Cargo.toml"), Path(folder, "Cargo.lock")
    t = toml.read_bytes().decode()
    old = VERSION.search(t)[1]
    suffix = re.sub(r"^\d+\.\d+\.\d+", "", old)
    v = text(new) + ("-hud" if suffix.startswith("-hud") else "")  # the host keeps its suffix, test ones go
    l = lock.read_bytes().decode()
    l2, k = re.subn(rf'(name = "{re.escape(package)}"\r?\nversion = ")[^"]+', rf"\g<1>{v}", l)
    if k != 1:
        sys.exit(f"{lock}: {package} found {k} times, nothing changed")
    toml.write_bytes(VERSION.sub(f'version = "{v}"', t, count=1).encode())
    lock.write_bytes(l2.encode())
    return old, v


def take(crates, used):
    branch = git("branch", "--show-current")
    if not branch or branch == "main":
        sys.exit("Take numbers on your own branch, not on main or a detached commit.")
    files = [f"{CRATES[c][0]}/{f}" for c in crates for f in ("Cargo.toml", "Cargo.lock")]
    if git("status", "--porcelain", "--", *files) or git("diff", "--cached", "--name-only"):
        sys.exit("Commit or unstage your changes first: this makes a commit of its own.")
    for _ in range(5):
        free = next_free(scan(True), used)
        done = [(c, *set_version(c, free[c])) for c in crates]
        git("commit", "-q", "-m", "Take " + ", ".join(f"{CRATES[c][0]} {v}" for c, _, v in done), "--", *files)
        if subprocess.run(["git", "push", "-q", "-u", "origin", branch]).returncode:
            sys.exit("Committed but NOT pushed: the numbers are not yours until the push works.")
        mine = {f"refs/heads/{branch}", f"refs/remotes/origin/{branch}"}
        now = scan(True)
        # Two branches took the same one at the same time: the first name in the alphabet keeps it.
        lost = [c for c, n, a, b in clashes(now) if c in crates and mine & {a, b}
                and min(short(a).split("/", 1)[-1], short(b).split("/", 1)[-1]) != branch.split("/", 1)[-1]]
        if not lost:
            for c, old, v in done:
                print(f"{c}: {old} -> {v}, yours")
            return
        print("Someone took the same number at the same time; trying the next one.")
    sys.exit("Could not settle on a number after 5 tries.")


def tree_versions():
    return {c: VERSION.search(Path(f, "Cargo.toml").read_text(encoding="utf-8"))[1] for c, (f, _) in CRATES.items()}


def release(found):
    v = tree_versions()
    want = {c: text(num(x)) for c, x in v.items()}
    bad = []
    for c, (folder, package) in CRATES.items():
        m = re.search(rf'name = "{re.escape(package)}"\nversion = "([^"]+)"', Path(folder, "Cargo.lock").read_text(encoding="utf-8"))
        if not m or m[1] != v[c]:
            bad.append(f"{folder}/Cargo.lock says {m and m[1]}, Cargo.toml {v[c]}")
        if "prueba" in v[c] or "test" in v[c]:
            bad.append(f"{folder}: {v[c]} is a test number")
    notes = Path("packaging/RELEASE_NOTES.md").read_text(encoding="utf-8")
    readme = Path("README.md").read_text(encoding="utf-8")
    head = f"Mod {want['mod']} · host {want['host']} · HUD {want['hud']} · launcher {want['launcher']}"
    if head not in notes:
        bad.append(f"RELEASE_NOTES.md: no line with '{head}'")
    if f"gta6-vr-v{want['mod']}.zip" not in notes:
        bad.append(f"RELEASE_NOTES.md: the download is not gta6-vr-v{want['mod']}.zip")
    status = f"mod {want['mod']}, host {want['host']}, HUD {want['hud']}, launcher {want['launcher']}"
    if status not in readme:
        bad.append(f"README.md: the status line does not say '{status}'")
    tags = [t for t in (git("ls-remote", "--tags", "origin") or "").splitlines() if not t.endswith("^{}")]
    last = max((num(t.rsplit("/v", 1)[-1]) for t in tags), default=(0, 0, 0))
    if num(want["mod"]) <= last:
        bad.append(f"mod {want['mod']} is not newer than the last tag, v{text(last)}")
    elif f"### New since {text(last)}" not in notes:
        bad.append(f"RELEASE_NOTES.md: no '### New since {text(last)}' (the last release)")
    for n in re.findall(r"^### New since (\S+)", notes, re.M):
        if num(n) != last:
            bad.append(f"RELEASE_NOTES.md: 'New since {n}' should now be 'New in <the release it came out in>'")
    if last > (0, 0, 0):
        tag = f"refs/tags/v{text(last)}"
        git("fetch", "-q", "origin", f"{tag}:{tag}", ok=True)
        for c, (folder, _) in CRATES.items():
            m = VERSION.search(git("show", f"{tag}:{folder}/Cargo.toml", ok=True) or "")
            if m and num(m[1]) == num(v[c]) and git("diff", "--name-only", tag, "--", folder):
                bad.append(f"{c}: changed since v{text(last)} and still {want[c]}; take a new number")
    bad += [f"{c} {n}: different code in {short(a)} and {short(b)}" for c, n, a, b in clashes(found) if n == want[c]]
    print(head)
    return bad


# What the zip must hold. larp-vr's launcher installs our releases by these names and looks for these texts.
NEEDED = ["GTA6-VR.exe", "INSTALL.txt", "LICENSE", "THIRD_PARTY.md", "GUIDE.html", "GUIA.html", "LINUX.md",
          "play_vr_vodka.cmd", "play_vr_vodka.sh"] + [f"mods/{d}.{e}" for d in ("vivr", "vivr_host", "vivr_hud") for e in ("dll", "toml")]
LARPVR = [b"viper_queue_action", b"viper_input_hook", b"VIPER_LINK", b"aim_dot", b"larpvr_view", b"own_menu"]


def check_zip(path):
    v, bad = tree_versions(), []
    name = f"gta6-vr-v{text(num(v['mod']))}"
    p = Path(path)
    if p.name != name + ".zip":
        bad.append(f"the file is called {p.name}, not {name}.zip")
    z = zipfile.ZipFile(p)
    files = {n.replace("\\", "/") for n in z.namelist()}
    for f in NEEDED:
        if f"{name}/{f}" not in files:
            bad.append(f"missing: {f}")
    extra = [f for f in files if re.search(r"\.(log|pdb|antes-.*|asi)$", f) or "PDAFW" in f]
    bad += [f"should not be in it: {f}" for f in extra]
    def read(f):
        return z.read(f"{name}/{f}") if f"{name}/{f}" in files else b""
    for c in ("mod", "host", "hud"):
        dll = CRATES[c][0]
        data = read(f"mods/{dll}.dll")
        if data and v[c].encode() not in data:
            bad.append(f"{dll}.dll does not hold the text {v[c]}: built from another version?")
        shipped = Path(dll, f"{dll}.toml").read_bytes().replace(b"\r\n", b"\n")
        if read(f"mods/{dll}.toml").replace(b"\r\n", b"\n") != shipped:
            bad.append(f"{dll}.toml is not the one in this tree")
    bad += [f"vivr.dll without {t.decode()} (larp-vr needs it)" for t in LARPVR if read("mods/vivr.dll") and t not in read("mods/vivr.dll")]
    for f in files:
        if re.search(rb"[A-Za-z]:\\Users\\(?!runneradmin|Public|<)[^\\\0]{1,40}\\", z.read(f)):
            bad.append(f"{f}: a path from someone's own PC")
    print(f"sha256 {hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}, {len(files)} files")
    return bad


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("what", nargs="?", default="list", choices=["list", "take", "release", "zip"])
    a.add_argument("args", nargs="*")
    a.add_argument("--used", action="append", default=[], metavar="CRATE=NUMBER")
    a.add_argument("--no-fetch", action="store_true")
    o = a.parse_args()
    top = git("rev-parse", "--show-toplevel")
    import os
    path = os.path.abspath(o.args[0]) if o.what == "zip" and o.args else None
    os.chdir(top)
    used = {}
    for u in o.used:
        c, _, n = u.partition("=")
        if c not in CRATES or num(n) == (0, 0, 0):
            sys.exit(f"--used {u}: write it as mod=0.9.250")
        used[c] = num(n)
    if o.what == "take":
        if not o.args or set(o.args) - set(CRATES):
            sys.exit("take what? any of: " + ", ".join(CRATES))
        return take(list(dict.fromkeys(o.args)), used)
    if o.what == "zip":
        if not path:
            sys.exit("which zip?")
        bad = check_zip(path)
    else:
        found = scan(not o.no_fetch)
        if o.what == "list":
            sys.exit(1 if show(found, used) else 0)
        bad = release(found)
    for b in bad:
        print("WRONG:", b)
    print("All good." if not bad else f"{len(bad)} to fix.")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
