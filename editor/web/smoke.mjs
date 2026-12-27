// Opens the built page in a headless browser and compares it with what the desktop editor makes.
// Usage: node smoke.mjs <dist> <folder with expected.json> <browser>
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { extname, join, normalize } from "node:path";

const [dist, folder, browser] = process.argv.slice(2);
const expected = JSON.parse(await readFile(join(folder, "expected.json"), "utf8"));
const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm" };
const profile = await mkdtemp(join(tmpdir(), "lytkit-smoke-"));
const problems = [];
const report = (problem) => errorsExpected || problems.push(problem);
let errorsExpected = false;
let broken = false;
const sleep = (time) => new Promise((done) => setTimeout(done, time));

async function until(what, check) {
  const end = Date.now() + 30_000;
  for (;;) {
    const value = await check();
    if (value) return value;
    if (Date.now() > end || problems.length) throw new Error(`waited for ${what}`);
    await sleep(50);
  }
}

// The site is below the root of its address, like on GitHub Pages.
const server = createServer(async (request, response) => {
  const path = normalize(new URL(request.url, "http://localhost").pathname);
  const name = path === "/lytkit/" ? "/index.html" : path.replace(/^\/lytkit/, "");
  try {
    if (broken && extname(name) === ".wasm") throw new Error("not found");
    const data = await readFile(join(dist, name));
    response.writeHead(200, { "content-type": types[extname(name)] ?? "application/octet-stream" });
    response.end(data);
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise((done) => server.listen(0, "127.0.0.1", done));
const site = `http://127.0.0.1:${server.address().port}/lytkit/`;

const process_ = spawn(browser, [
  "--headless=new",
  "--no-sandbox",
  "--no-first-run",
  "--use-angle=swiftshader",
  "--enable-unsafe-swiftshader",
  "--window-size=1280,800",
  "--remote-debugging-port=0",
  `--user-data-dir=${profile}`,
  "about:blank",
], { stdio: "ignore" });

let failed;
try {
  const port = await until("the browser", async () => {
    const file = await readFile(join(profile, "DevToolsActivePort"), "utf8").catch(() => "");
    return file.split("\n")[0];
  });
  const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const socket = new WebSocket(pages.find((page) => page.type === "page").webSocketDebuggerUrl);
  await new Promise((done) => socket.addEventListener("open", done, { once: true }));

  let count = 0;
  const waiting = new Map();
  let prompts = 0;
  let chooser;
  socket.addEventListener("message", ({ data }) => {
    const { id, method, params, result, error } = JSON.parse(data);
    if (id) {
      const [done, fail] = waiting.get(id);
      error ? fail(new Error(error.message)) : done(result);
    } else if (method === "Runtime.exceptionThrown") {
      const { text, exception } = params.exceptionDetails;
      report(`${text} ${exception?.description ?? ""}`);
    } else if (method === "Runtime.consoleAPICalled" && params.type === "error") {
      report(params.args.map((arg) => arg.value ?? arg.description).join(" "));
    } else if (method === "Log.entryAdded" && params.entry.level === "error") {
      report(`${params.entry.text} ${params.entry.url ?? ""}`);
    } else if (method === "Page.fileChooserOpened") {
      chooser = params.backendNodeId;
    } else if (method === "Page.javascriptDialogOpening") {
      prompts += 1;
      send("Page.handleJavaScriptDialog", { accept: true });
    }
  });
  const send = (method, params = {}) =>
    new Promise((done, fail) => {
      count += 1;
      waiting.set(count, [done, fail]);
      socket.send(JSON.stringify({ id: count, method, params }));
    });
  const run = async (expression) => {
    const { result, exceptionDetails } = await send("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (exceptionDetails) throw new Error(exceptionDetails.text);
    return result.value;
  };
  const picture = (hash) =>
    until(`the picture ${hash}`, async () => {
      // The page cannot answer while it reloads.
      const shown = await run("window.lytkitPicture?.()").catch(() => null);
      return shown === hash;
    });
  const key = async (key, code, modifiers) => {
    const event = { key, code: `Key${key.toUpperCase()}`, windowsVirtualKeyCode: code, modifiers };
    await send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...event });
    await send("Input.dispatchKeyEvent", { type: "keyUp", ...event });
  };
  const click = async (x, y) => {
    const event = { x, y, button: "left", clickCount: 1 };
    await send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
    await send("Input.dispatchMouseEvent", { type: "mousePressed", ...event });
    await sleep(100);
    await send("Input.dispatchMouseEvent", { type: "mouseReleased", ...event });
  };
  const screenshot = async (name) => {
    const { data } = await send("Page.captureScreenshot");
    await writeFile(join(folder, name), Buffer.from(data, "base64"));
  };

  for (const domain of ["Page", "Runtime", "Log"]) await send(`${domain}.enable`);
  await send("Browser.setDownloadBehavior", { behavior: "allow", downloadPath: folder });
  await send("Emulation.setDeviceMetricsOverride", {
    width: 1280,
    height: 800,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await send("Page.navigate", { url: site });
  await until("the start page", () =>
    run('document.documentElement.dataset.state === "ready"').catch(() => false),
  );
  await sleep(300);
  await screenshot("start.png");

  // The button opens the file dialog of the browser.
  await send("Page.setInterceptFileChooserDialog", { enabled: true });
  await click(expected.open[0], expected.open[1]);
  const input = await until("the file dialog", () => chooser);
  const chosen = expected.archives[0];
  await send("DOM.setFileInputFiles", { files: [join(folder, chosen.name)], backendNodeId: input });
  await picture(chosen.hash);
  await send("Page.navigate", { url: "about:blank" });
  const start = Date.now();
  await send("Page.navigate", { url: `${site}#sample` });
  await picture(expected.sample);
  console.log(`the sample was drawn after ${Date.now() - start} ms`);
  await until("the loading screen to go", () => run('document.getElementById("status").hidden'));
  await screenshot("sample.png");

  // An archive that is dropped opens, and saving gives the same bytes back.
  for (const { name, hash } of expected.archives) {
    const data = (await readFile(join(folder, name))).toString("base64");
    await run(`(() => {
      const bytes = Uint8Array.from(atob("${data}"), (c) => c.charCodeAt(0));
      const dataTransfer = new DataTransfer();
      dataTransfer.items.add(new File([bytes], "saved-${name}"));
      const canvas = document.getElementById("editor");
      canvas.dispatchEvent(new DragEvent("drop", { dataTransfer, bubbles: true, cancelable: true }));
    })()`);
    await picture(hash);
    await click(640, 20);
    await key("s", 83, 2 | 8);
    const saved = await until(`saved-${name}`, () =>
      readFile(join(folder, `saved-${name}`)).catch(() => null),
    );
    const original = await readFile(join(folder, name));
    if (!saved.equals(original)) throw new Error(`${name} was not saved as it was opened`);
  }
  await screenshot("archive.png");

  // Only a changed archive asks before the page is left.
  await send("Page.reload");
  await picture(expected.sample);
  if (prompts !== 0) throw new Error("the page asked without a change");
  await click(expected.star[0], expected.star[1]);
  await sleep(200);
  await send("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "Delete", code: "Delete", windowsVirtualKeyCode: 46 });
  await until("a change", () => run('"changed" in document.documentElement.dataset'));
  await picture(expected.changed);
  await screenshot("changed.png");
  await send("Page.reload");
  await picture(expected.sample);
  if (prompts !== 1) throw new Error("the page did not ask before it was left");

  // A page that cannot start says so.
  const errorScreen = async (what, reason) => {
    await send("Page.reload", { ignoreCache: true });
    await until(`the error screen ${what}`, () =>
      run(`document.documentElement.dataset.state === "failed" &&
        !document.getElementById("status").hidden &&
        document.getElementById("message").textContent.includes("could not start") &&
        document.getElementById("detail").textContent.includes("${reason}")`).catch(() => false),
    );
  };
  errorsExpected = true;
  broken = true;
  await errorScreen("without the program", "404");
  broken = false;
  await send("Page.addScriptToEvaluateOnNewDocument", {
    source: "HTMLCanvasElement.prototype.getContext = () => null;",
  });
  await errorScreen("without WebGL", "WebGL");
  await screenshot("error.png");
} catch (error) {
  failed = error;
} finally {
  const closed = new Promise((done) => process_.once("exit", done));
  process_.kill();
  await closed;
  server.close();
  await rm(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
for (const problem of problems) console.error(`the page logged: ${problem}`);
if (failed) console.error(failed.message);
const names = (await readdir(folder)).filter((name) => name.startsWith("saved-"));
console.log(`saved ${names.length} archives`);
process.exitCode = failed || problems.length ? 1 : 0;
