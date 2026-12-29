// Run with Node against the exact release module, prior to embedding it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { homedir, tmpdir } from "node:os";

const bytes = readFileSync(process.argv[2]);
// Catch leaked source paths in panic locations before shipping. Keep private
// matching text out of failures, including CI logs from a contributor's build.
const forbidden = /[a-z]:\/[a-z0-9._ -]{2,}\/|\/(?:users|home|\.cargo|\.rustup)\//;
const roots = [process.cwd(), homedir(), tmpdir(), process.env.CARGO_HOME,
  process.env.RUSTUP_HOME, process.env.CARGO_TARGET_DIR]
  .filter(s => s?.length > 3).map(s => s.toLowerCase().replaceAll("\\", "/").replace(/\/+$/,"") + "/");
for (const raw of [bytes.toString("latin1"), bytes.toString("utf16le"), bytes.subarray(1).toString("utf16le")]) {
  const value = raw.replaceAll("\\", "/").toLowerCase();
  if (forbidden.test(value) || roots.some(root => value.includes(root))) {
    throw Error("Reader contains a local path. Rebuild with the path remappings in docs/reader.md.");
  }
}

const module = new WebAssembly.Module(bytes);
assert.deepEqual(WebAssembly.Module.imports(module), []);
assert.deepEqual(WebAssembly.Module.exports(module).map(({name}) => name).sort(),
  ["allocate", "decode", "memory"]);

function run(raw) {
  const { memory, allocate, decode } = new WebAssembly.Instance(module, {}).exports;
  const bytes = Buffer.from(raw);
  assert.equal(allocate(0), 0);
  assert.equal(allocate(4 * 1024 * 1024 + 1), 0);
  const ptr = allocate(bytes.length);
  assert.ok(ptr);
  new Uint8Array(memory.buffer, ptr, bytes.length).set(bytes);
  assert.equal(decode(ptr + 1, bytes.length), 0n);
  assert.equal(decode(ptr, bytes.length + 1), 0n);
  const pair = decode(ptr, bytes.length);
  const start = Number(pair >> 32n);
  const size = Number(pair & 0xffff_ffffn);
  assert.ok(size > 0 && size <= 6 * 1024 * 1024);
  const result = JSON.parse(new TextDecoder("utf-8", {fatal:true}).decode(new Uint8Array(memory.buffer, start, size)));
  return result;
}

const [msg] = run("From: Dev <dev@example.test>\r\nSubject: Wash\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<h2>Check</h2><script>hidden</script><img src='http://localhost:81/tracker'><a href='https://actual.example.test'>label</a>");
const { blocks, links, ...plain } = msg;
assert.deepEqual(plain, {from:"Dev <dev@example.test>", from_addr:"dev@example.test", reply_to:null, cc:"", subject:"Wash", body:"Check\nlabel [https://actual.example.test]", html:true, attachments:[], id:"", date:"", to:"", calendar:""});
assert.deepEqual(blocks, [
  { start: 0, end: 5, style: "subheading" },
  { start: 13, end: 40, style: "destination" },
]);
assert.deepEqual(links, [{ label: 6, start: 13, end: 40 }]);
const [thread] = run("Subject: Reply\nIn-Reply-To: <test@example.test>\nReferences: <first@example.test> <test@example.test>\n\nHi");
assert.equal(thread.in_reply_to,"test@example.test");
assert.deepEqual(thread.references,["first@example.test","test@example.test"]);
const [files] = run("Subject: Review\nContent-Type: multipart/mixed; boundary=x\n\n--x\nContent-Type: text/plain\n\nHi\n--x\nContent-Type: text/plain\nContent-Disposition: attachment; filename=notes.txt\n\nRead only\n--x--\n");
assert.deepEqual(files.previews,[{part:0,text:"Read only"}]);
const [reply] = run("From: \"A, B\" <a@example.test>\nReply-To: Team <team@example.test>\nCc: c@example.test\n\nHello");
assert.equal(reply.from_addr, "a@example.test");
assert.equal(reply.reply_to, "team@example.test");
assert.equal(reply.cc, "c@example.test");
for (const value of ["", "a@example.test,b@example.test", "a@example.test\nREPLY-TO: b@example.test", "a\u202eb@example.test"]) {
  const [ambiguous] = run("From: a@example.test\nReply-To: " + value + "\n\nHello");
  assert.equal(ambiguous.reply_to, "");
}
const [hidden] = run("Subject: Hidden\nContent-Type: text/html\n\n<div hidden/>bait</div><script/>unwanted()</script><p>Visible</p>");
assert.equal(hidden.body, "Visible");
assert.equal(typeof run("nonsense"), "string");
assert.equal(run("From a@example.test Sun Apr 25 01:00:00 2021\nSubject: A\n\nHi\n".repeat(4)).length, 4);
const eml = "Subject: Apple\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nÅmål";
const [apple] = run([Buffer.byteLength(eml), eml + "<plist>metadata</plist>"].join("\n"));
assert.equal(apple.body, "Åmål");
assert.match(run(Buffer.from("d0cf11e0a1b11ae1", "hex")), /MSG/);
assert.match(run("!BDN"), /PST/);
console.log("Passed WASM import, export, size, pointer, HTML, mailbox and error checks.");
