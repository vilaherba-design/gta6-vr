#!/usr/bin/env python3
"""Version numbers of the three DLLs and the launcher, across every branch. Python 3.8+, only git needed.

  versions.py                      numbers in use, the next free ones, and clashes (exit 1 if there are any)
  versions.py take mod host        give this branch the next free numbers: edits Cargo.toml and Cargo.lock,
                                   commits, pushes and looks again, so that no other branch has the same one
  versions.py release              is this tree ready to be tagged? (numbers, locks, README, release notes)
  versions.py zip FILE.zip         is this release zip whole, and built from this tree?

Crates: mod (vivr), host (vivr_host), hud (vivr_hud), launcher.
A number that only exists on someone's disk cannot be seen from here: pass it with --used mod=0.9.250.
Numbers of deleted branches are seen only if the branch had a pull request or a release tag.
A clash is the same number on two branches with different code, neither of them made from the other.
"""
import argparse, hashlib, random, re, subprocess, sys, time, zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
CRATES = {"mod": ("vivr", "vivr"), "host": ("vivr_host", "vivr_host"),
          "hud": ("vivr_hud", "vivr_hud"), "launcher": ("launcher", "gta6-vr-launcher")}
# What each one is built from besides its own folder.
ALSO = {"mod": ["third_party/viper"], "hud": ["third_party/viper"]}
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


def each(f, items):
    """Several git calls at a time: one by one they take too long."""
    with ThreadPoolExecutor(8) as pool:
        return list(pool.map(f, items))


def version_at(ref, crate):
    m = VERSION.search(git("show", f"{ref}:{CRATES[crate][0]}/Cargo.toml", ok=True) or "")
    return m and m[1]


def source(ref, crate):
    """What a crate is built from at a ref: the ids of its folders."""
    return tuple(git("rev-parse", f"{ref}:{f}", ok=True) for f in [CRATES[crate][0]] + ALSO.get(crate, []))


def scan(fetch):
    """{crate: [(number, full version, ref, tree of its folder)]} for main and every branch not in it, here and on origin."""
    if fetch:
        git("fetch", "-q", "--prune", "origin", "+refs/heads/*:refs/remotes/origin/*")
    refs = [MAIN] + git("for-each-ref", "--no-merged", MAIN, "--format=%(refname)", "refs/heads", "refs/remotes/origin").splitlines()
    out = {c: [] for c in CRATES}
    pairs = [(ref, c) for ref in refs if not ref.endswith("/HEAD") for c in CRATES]
    for (ref, c), v, tree in each(lambda p: (p, version_at(*p), source(*p)), pairs):
        if v:
            out[c].append((num(v), v, ref, tree))
    return out


def taken_elsewhere(used):
    """The highest numbers in pull requests whose branch may be gone and in release tags, joined with the ones passed by hand."""
    top = dict(used)
    git("fetch", "-q", "origin", "+refs/pull/*/head:refs/versions/pr/*", ok=True)
    tags = [num(t.rsplit("/v", 1)[-1]) for t in (git("ls-remote", "--tags", "origin") or "").splitlines()]
    top["mod"] = max(tags + [top.get("mod", (0, 0, 0))])
    refs = git("for-each-ref", "--no-merged", MAIN, "--format=%(refname)", "refs/versions/pr").splitlines()
    for c, v in each(lambda p: (p[1], version_at(*p)), [(ref, c) for ref in refs for c in CRATES]):
        top[c] = max(top.get(c, (0, 0, 0)), num(v or ""))
    return top


def related(a, b):
    return any(subprocess.run(["git", "merge-base", "--is-ancestor", x, y], capture_output=True).returncode == 0
               for x, y in ((a, b), (b, a)))


def clashes(found, same_code_too=False):
    """The same number (main's or a newer one) on two branches with different code, neither made from the other."""
    out = []
    for c, rows in found.items():
        rows = [r for r in rows if r[0] >= rows[0][0]]
        for i, (n, v, ref, tree) in enumerate(rows):
            for n2, _, ref2, tree2 in rows[i + 1:]:
                if n == n2 and (same_code_too or tree != tree2) and not related(ref, ref2) and not unnumbered_at(c, n, ref, ref2):
                    out.append((c, text(n), ref, ref2))
    return out


def unnumbered_at(c, n, *refs):
    """Has one of these branches simply not taken a number yet? Then it is in that list, not a clash."""
    for ref in refs:
        base = ref != MAIN and git("merge-base", MAIN, ref, ok=True)
        m = base and VERSION.search(git("show", f"{base}:{CRATES[c][0]}/Cargo.toml", ok=True) or "")
        if m and num(m[1]) == n:
            return True
    return False


def unnumbered(found):
    """Branches that change a crate and still carry the number it had where they left main."""
    out = []
    for c, rows in found.items():
        folder = CRATES[c][0]
        for _, v, ref, tree in rows[1:]:
            base = git("merge-base", MAIN, ref, ok=True)
            m = base and VERSION.search(git("show", f"{base}:{folder}/Cargo.toml", ok=True) or "")
            if m and m[1] == v and source(base, c) != tree:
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


def edited(crate, new):
    """The two files of a crate with the new number, still unwritten."""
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
    return old, v, {toml: VERSION.sub(f'version = "{v}"', t, count=1).encode(), lock: l2.encode()}


def take(crates, used):
    branch = git("branch", "--show-current")
    if not branch or branch == "main":
        sys.exit("Take numbers on your own branch, not on main or a detached commit.")
    files = [f"{CRATES[c][0]}/{f}" for c in crates for f in ("Cargo.toml", "Cargo.lock")]
    if git("status", "--porcelain", "--", *files) or git("diff", "--cached", "--name-only"):
        sys.exit("Commit or unstage your changes first: this makes a commit of its own.")
    git("fetch", "-q", "--prune", "origin", "+refs/heads/*:refs/remotes/origin/*")
    ahead = git("log", "--oneline", "HEAD", "--not", "--remotes=origin")
    if ahead:
        sys.exit("Push these first, or they would go out with the number:\n" + ahead)
    used = taken_elsewhere(used)
    for _ in range(5):
        free = next_free(scan(True), used)
        done = [(c, *edited(c, free[c])) for c in crates]
        for d in done:
            for f, data in d[3].items():
                f.write_bytes(data)
        git("commit", "-q", "-m", "Take " + ", ".join(f"{CRATES[c][0]} {v}" for c, _, v, _ in done) + f" ({branch})", "--", *files)
        if subprocess.run(["git", "push", "-q", "-u", "origin", branch]).returncode:
            sys.exit("Committed but NOT pushed: the numbers are not yours until the push works.")
        mine = {f"refs/heads/{branch}", f"refs/remotes/origin/{branch}"}
        now = scan(True)
        # Another branch has the same one (taken at the same time; its code may still be equal): always move on.
        # Who looked first and saw nobody was told it is theirs, so there is no rule by which to keep it.
        lost = [c for c, n, a, b in clashes(now, same_code_too=True) if c in crates and mine & {a, b}]
        if not lost:
            for c, old, v, _ in done:
                print(f"{c}: {old} -> {v}, yours")
            return
        print("Someone took the same number at the same time; trying the next one.")
        time.sleep(random.uniform(0, 3))
    sys.exit("Could not settle on a number after 5 tries.")


def tree_versions():
    return {c: VERSION.search(Path(f, "Cargo.toml").read_text(encoding="utf-8"))[1] for c, (f, _) in CRATES.items()}


def release(found):
    v = tree_versions()
    want = {c: text(num(x)) for c, x in v.items()}
    bad = []
    if git("status", "--porcelain"):
        bad.append("there are changes not committed: a tag takes the commit, not the files you see")
    if subprocess.run(["git", "merge-base", "--is-ancestor", MAIN, "HEAD"], capture_output=True).returncode:
        bad.append("this commit does not have everything that is in origin/main")
    if not git("branch", "-r", "--contains", "HEAD"):
        bad.append("this commit is not pushed")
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
            if m and num(m[1]) == num(v[c]) and git("diff", "--name-only", tag, "--", folder, *ALSO.get(c, [])):
                bad.append(f"{c}: changed since v{text(last)} and still {want[c]}; take a new number")
    bad += [f"{c} {n}: different code in {short(a)} and {short(b)}" for c, n, a, b in clashes(found) if n == want[c]]
    print(f"{head}\ncommit {git('rev-parse', 'HEAD')}")
    return bad


# What the zip must hold. larp-vr's launcher installs our releases by these names and looks for these texts.
NEEDED = ["GTA6-VR.exe", "INSTALL.txt", "LICENSE", "DejaVu-LICENSE", "THIRD_PARTY.md", "GUIDE.html", "GUIA.html", "LINUX.md",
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
    ok = re.compile(r"GTA6-VR\.exe|(DejaVu-)?LICENSE|play_vr_vodka\.(cmd|sh)|[\w-]+\.(txt|md|html|png)|guide/[\w/-]+\.(svg|jpg|png)|mods/vivr(_host|_hud)?\.(dll|toml)")
    extra = [f for f in files if not f.endswith("/") and not (f.startswith(name + "/") and ok.fullmatch(f[len(name) + 1:]))]
    bad += [f"should not be in it: {f}" for f in extra]
    def read(f):
        return z.read(f"{name}/{f}") if f"{name}/{f}" in files else b""
    for c in CRATES:
        dll = CRATES[c][0]
        file = "GTA6-VR.exe" if c == "launcher" else f"mods/{dll}.dll"
        data = read(file)
        if data and not (data[:2] == b"MZ" and re.search(rb"(?<![\d.])" + re.escape(v[c].encode()) + rb"(?!\d)", data)):
            bad.append(f"{file} does not hold the text {v[c]}: built from another version?")
        if c == "launcher":
            continue
        shipped = Path(dll, f"{dll}.toml").read_bytes().replace(b"\r\n", b"\n")
        if read(f"mods/{dll}.toml").replace(b"\r\n", b"\n") != shipped:
            bad.append(f"{dll}.toml is not the one in this tree")
    bad += [f"vivr.dll without {t.decode()} (larp-vr needs it)" for t in LARPVR if read("mods/vivr.dll") and t not in read("mods/vivr.dll")]
    for f in files:
        if re.search(rb"(?:[A-Za-z]:[\\/]+Users[\\/]+|/home/|/Users/)(?!runneradmin|runner/|Public|<|%|\$)[\w.-]{1,40}[\\/]", z.read(f)):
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
        used = used if o.no_fetch or o.what == "release" else taken_elsewhere(used)
        if o.what == "list":
            sys.exit(1 if show(found, used) else 0)
        bad = release(found)
    for b in bad:
        print("WRONG:", b)
    print("All good." if not bad else f"{len(bad)} to fix.")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
