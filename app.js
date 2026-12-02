// UI for the khpdf browser demo. All conversion happens in worker.js (WebAssembly).

const $ = (sel) => document.querySelector(sel);
const worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });

let current = null; // { name, markdown, json }
let jobId = 0;
let view = "text";

worker.onmessage = ({ data }) => {
  if (data.type === "version") {
    const v = $("#version");
    if (v) v.textContent = `v${data.version}`;
  } else if (data.type === "result" && data.id === jobId) {
    show(data.result);
  } else if (data.type === "error" && data.id === jobId) {
    setStatus(`Could not read this PDF: ${data.message}`, true);
  }
};
worker.onerror = () => setStatus("The converter failed to load in this browser.", true);
worker.postMessage({ type: "version" });

function setStatus(text, isError = false) {
  const el = $("#status");
  el.textContent = text;
  el.classList.toggle("err", isError);
}

async function handle(file) {
  if (!file) return;
  if (!/\.pdf$/i.test(file.name) && file.type !== "application/pdf") {
    setStatus("That doesn't look like a PDF.", true);
    return;
  }
  current = { name: file.name.replace(/\.pdf$/i, "") };
  $("#result").hidden = true;
  setStatus(`Reading ${file.name} (${(file.size / 1048576).toFixed(1)} MB)…`);
  const bytes = await file.arrayBuffer();
  jobId += 1;
  worker.postMessage({ type: "convert", id: jobId, bytes, pageMarkers: $("#markers").checked }, [bytes]);
}

function show(r) {
  Object.assign(current, { markdown: r.markdown, json: r.json });
  const khmer = [...r.markdown].filter((c) => c >= "ក" && c <= "៿").length;
  const stats = [
    [`${r.pages} page${r.pages === 1 ? "" : "s"}`],
    [`${khmer.toLocaleString()} Khmer characters`],
    [r.ms < 1000 ? `${r.ms} ms` : `${(r.ms / 1000).toFixed(1)} s`],
  ];
  if (r.sideways) stats.push([`${r.sideways} sideways page${r.sideways === 1 ? "" : "s"} turned`]);
  if (r.needs_ocr.length) stats.push([`OCR needed: page ${r.needs_ocr.join(", ")}`, "warn"]);
  $("#stats").replaceChildren(
    ...stats.map(([text, cls]) => Object.assign(document.createElement("span"), {
      className: `stat ${cls ?? ""}`, textContent: text,
    })),
  );
  $("#view-text").innerHTML = renderMarkdown(r.markdown);
  $("#view-md").textContent = r.markdown;
  $("#view-json").textContent = r.json;
  $("#result").hidden = false;
  setStatus(khmer === 0 && r.needs_ocr.length
    ? "No text layer found: this looks like a scanned PDF."
    : `Done: ${current.name}.pdf`);
}

// Minimal Markdown renderer for khpdf's own output: headings, lists, tables, page markers.
function renderMarkdown(md) {
  const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
  const out = [];
  const lines = md.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (!line.trim()) continue;
    const page = line.match(/^<!--\s*page\s+(\d+)\s*-->$/i);
    const heading = line.match(/^(#{1,6})\s+(.*)$/);
    if (page) out.push(`<div class="page">Page ${page[1]}</div>`);
    else if (heading) out.push(`<h${heading[1].length}>${esc(heading[2])}</h${heading[1].length}>`);
    else if (line.startsWith("|")) {
      const rows = [];
      while (i < lines.length && lines[i].startsWith("|")) rows.push(lines[i++]);
      i--;
      const cells = (row) => row.slice(1, -1).split(" | ").map((c) => esc(c.trim()));
      const body = rows.filter((r) => !/^\|\s*-{3}/.test(r));
      out.push(`<table>${body.map((r, n) => `<tr>${cells(r).map((c) => n === 0 ? `<th>${c}</th>` : `<td>${c}</td>`).join("")}</tr>`).join("")}</table>`);
    } else if (/^([-*•]|\S{1,3}[.)])\s/.test(line)) out.push(`<p style="margin-left:1.2em">${esc(line)}</p>`);
    else out.push(`<p>${esc(line)}</p>`);
  }
  return out.join("\n");
}

function download(text, ext, type) {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const a = Object.assign(document.createElement("a"), { href: url, download: `${current.name}.${ext}` });
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

$("#file").addEventListener("change", (e) => handle(e.target.files[0]));
const drop = $("#drop");
drop.addEventListener("dragover", (e) => { e.preventDefault(); drop.classList.add("over"); });
drop.addEventListener("dragleave", () => drop.classList.remove("over"));
drop.addEventListener("drop", (e) => {
  e.preventDefault();
  drop.classList.remove("over");
  handle(e.dataTransfer.files[0]);
});

document.querySelectorAll("#view-tabs [role=tab]").forEach((tab) =>
  tab.addEventListener("click", () => {
    view = tab.dataset.view;
    document.querySelectorAll("#view-tabs [role=tab]").forEach((t) => t.setAttribute("aria-selected", t === tab));
    document.querySelectorAll("[data-panel]").forEach((p) => (p.hidden = p.dataset.panel !== view));
  }),
);

$("#copy").addEventListener("click", async () => {
  const text = view === "json" ? current.json : current.markdown;
  await navigator.clipboard.writeText(text);
  $("#copy").textContent = "Copied";
  setTimeout(() => ($("#copy").textContent = "Copy"), 1200);
});
$("#dl-md").addEventListener("click", () => download(current.markdown, "md", "text/markdown"));
$("#dl-json").addEventListener("click", () => download(current.json, "json", "application/json"));
