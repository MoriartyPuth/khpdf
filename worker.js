// Runs khpdf (WebAssembly) off the main thread so large PDFs don't freeze the page.
import init, { convert, version } from "./pkg/khpdf_web.js";

const ready = init();

self.onmessage = async ({ data }) => {
  await ready;
  if (data.type === "version") {
    self.postMessage({ type: "version", version: version() });
    return;
  }
  const started = performance.now();
  try {
    const result = JSON.parse(convert(new Uint8Array(data.bytes), data.pageMarkers));
    result.ms = Math.round(performance.now() - started);
    self.postMessage({ type: "result", id: data.id, result });
  } catch (err) {
    self.postMessage({ type: "error", id: data.id, message: String(err?.message ?? err) });
  }
};
