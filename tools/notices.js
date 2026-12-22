// Writes THIRD-PARTY-NOTICES.txt from what is actually built in.
// Run after changing a dependency:  node tools/notices.js   (with cargo on PATH)
const { execFileSync } = require("child_process"), fs = require("fs"), path = require("path");
const root = path.dirname(__dirname);
const cargo = (...a) => execFileSync("cargo", a, { cwd: root, encoding: "utf8", maxBuffer: 1 << 28 });
const host = /host: (\S+)/.exec(execFileSync("rustc", ["-vV"], { encoding: "utf8" }))[1];
const used = new Set(cargo("tree", "-e", "normal", "--prefix", "none", "--locked").split(/\r?\n/).filter(Boolean).map((l) => l.split(" ").slice(0, 2).join("@").replace("@v", "@")));
const all = JSON.parse(cargo("metadata", "--format-version", "1", "--locked", "--filter-platform", host)).packages
  .filter((p) => p.name !== "spillrom" && used.has(`${p.name}@${p.version}`))
  .sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
if (all.length < 50) throw new Error("found too few packages");
const clean = (s) => s.replace(/\r/g, "").replace(/[ \t]+$/gm, "").trim();
const mit = new Map(), other = new Map(), apache = [];
let apacheText;
const add = (m, k, v) => m.set(k, [...(m.get(k) || []), v]);
for (const p of all) {
  const dir = path.dirname(p.manifest_path), id = `${p.name} ${p.version}`;
  const files = fs.readdirSync(dir).filter((f) => /^(licen[sc]e|copying|notice|unlicense)/i.test(f)).map((f) => [f, clean(fs.readFileSync(path.join(dir, f), "utf8"))]);
  const isMit = (t) => /Permission is hereby granted, free of charge/.test(t);
  for (const [, t] of files) if (/Apache License/.test(t) && /END OF TERMS/.test(t)) apacheText ??= t.slice(t.indexOf("Apache License"), t.indexOf("END OF TERMS") + 27);
  const m = files.find((f) => isMit(f[1]));
  if (/\bMIT\b/.test(p.license) && m) {
    const who = m[1].slice(0, m[1].indexOf("Permission is hereby")).split("\n").filter((l) => /copyright/i.test(l)).map((l) => l.trim());
    add(mit, who.join("; ") || `The ${p.name} authors`, id);
  } else if (/Apache-2\.0/.test(p.license)) {
    apache.push(id);
  } else if (files.length) {
    add(other, files.map((f) => f[1]).join("\n\n"), id);
  } else throw new Error(`${id}: ${p.license}, no licence text`);
  // Licences that apply in addition, and notices that must follow along.
  if (/AND .*Unicode-3\.0/.test(p.license)) add(other, files.find((f) => /unicode/i.test(f[0]))[1], `${id} (data)`);
  for (const [f, t] of files) if (/^notice/i.test(f)) add(other, t, `${id} (notice)`);
}
const mitText = `Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`;
const bar = "\n\n" + "-".repeat(60) + "\n\n";
const out = [
  "Third-party software in Spillrom\n\nMade by tools/notices.js. Where a project offers several licences, MIT is used when its text comes with the package, otherwise Apache-2.0.",
  "The Rust standard library, copyright The Rust Project Developers: MIT licence, below.\n\nWindows builds made with llvm-mingw also contain start-up code from mingw-w64 (public domain and Zope Public License 2.1) and LLVM's compiler-rt and libunwind (Apache-2.0 with LLVM exception).",
  "MIT licence\n\n" + [...mit].sort((a, b) => a[1][0].localeCompare(b[1][0])).map(([who, ids]) => `${ids.join(", ")}\n${who}`).join("\n\n") + "\n\n" + mitText,
  `Apache License 2.0\n\n${apache.join(", ")}\n\n${apacheText}`,
  ...[...other].map(([t, ids]) => `${[...new Set(ids)].join(", ")}\n\n${t}`),
  "Typeface: Barlow, changed so that figures have equal widths\n\n" + clean(fs.readFileSync(path.join(root, "assets/fonts/OFL.txt"), "utf8")),
].join(bar) + "\n";
fs.writeFileSync(path.join(root, "THIRD-PARTY-NOTICES.txt"), out);
console.log(`${all.length} packages, ${(out.length / 1024).toFixed(0)} kB. MIT ${[...mit.values()].flat().length}, Apache ${apache.length}, other ${other.size} texts`);
