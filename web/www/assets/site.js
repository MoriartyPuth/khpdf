// khpdf site: theme toggle, copy buttons, and the before/after examples.
// Example text is real output on public PDFs: Poppler's pdftotext vs khpdf, same page.

const EXAMPLES = [
  {
    tab: "World Bank",
    before: "ការររៀបចំត្រកបខ័ណឌត្ររប់ត្ររងបរ ិសាាន និងសងគរ\nសត្រាប់ររត្រាងត្ររប់ត្ររងាននិ័័គរត្រះមរននតរាគ",
    after: "ការរៀបចំក្របខ័ណ្ឌគ្រប់គ្រងបរិស្ថាន និងសង្គម\nសម្រាប់គម្រោងគ្រប់គ្រងហានិភ័យគ្រោះមហន្តរាយ",
    why: "<b>Made in Word with Khmer OS fonts.</b> Word labels each shared glyph with the first word it appeared in, so the pre-base <span class=kh>្រ</span> reads as <span class=kh>ត្រ</span> on every page. khpdf reads the embedded font instead.",
  },
  {
    tab: "UNDP 2024",
    before: "ទិ ិដ្ឋឋភាាពទូូ ទៅ�ៅ\nកាារអភិិវឌ្ឍឍមនុុស្សស គឺឺកាារផ្តោ�ោ�តលើ�ើមនុុស្សស",
    after: "ទិដ្ឋភាពទូទៅ\nការអភិវឌ្ឍមនុស្ស គឺការផ្តោតលើមនុស្ស",
    why: "<b>Made in InDesign.</b> Letters such as <span class=kh>ភា</span> are drawn as one combined glyph plus an invisible placeholder that repeats the vowel. khpdf drops the repeats.",
  },
  {
    tab: "ILO (Limon)",
    before: "GarmÖkfa\nesckþIEføgGMNrKuN",
    after: "អារម្ភកថា\nសេចក្តីថ្លែងអំណរគុណ",
    mono: true,
    why: "<b>Typed in the Limon legacy font.</b> The text is stored as Latin letters that only look Khmer on screen, split across several font copies. khpdf joins and decodes them.",
  },
  {
    tab: "ADB 2014",
    before: "ប្រពេសកម្ពុជា (១៧ ធ្នូ ២០១៤)\nប្រពេសពនេះ អាតទញប្រពោជន៍េីសហគម្ន៍ពសដ្ាកិតចអាស៊ាន (AEC)",
    after: "ប្រទេសកម្ពុជា (១៧ ធ្នូ ២០១៤)\nប្រទេសនេះ អាចទាញប្រយោជន៍ពីសហគមន៍សេដ្ឋកិច្ចអាស៊ាន (AEC)",
    why: "<b>A font copy lost its tables.</b> The embedded font dropped <span class=kh>្</span> and <span class=kh>ា</span> from its character map. khpdf works them out from the font's own letter-combining rules.",
  },
];

(function () {
  const root = document.documentElement;
  document.getElementById("theme")?.addEventListener("click", () => {
    const dark = root.dataset.theme
      ? root.dataset.theme === "dark"
      : matchMedia("(prefers-color-scheme: dark)").matches;
    root.dataset.theme = dark ? "light" : "dark";
    try { localStorage.setItem("theme", root.dataset.theme); } catch (e) {}
  });

  document.querySelectorAll("[data-copy]").forEach((btn) =>
    btn.addEventListener("click", async () => {
      const text = document.querySelector(btn.dataset.copy).textContent;
      try { await navigator.clipboard.writeText(text); btn.textContent = "Copied"; }
      catch (e) { btn.textContent = "Select it"; }
      setTimeout(() => (btn.textContent = "Copy"), 1400);
    }),
  );

  const tabs = document.getElementById("ex-tabs");
  if (!tabs) return;
  const show = (i) => {
    const ex = EXAMPLES[i];
    tabs.querySelectorAll("button").forEach((b, n) => b.setAttribute("aria-selected", n === i));
    const before = document.getElementById("ex-before");
    before.textContent = ex.before;
    before.classList.toggle("mono", !!ex.mono);
    document.getElementById("ex-after").textContent = ex.after;
    document.getElementById("ex-why").innerHTML = ex.why;
  };
  EXAMPLES.forEach((ex, i) => {
    const b = document.createElement("button");
    b.setAttribute("role", "tab");
    b.textContent = ex.tab;
    b.addEventListener("click", () => show(i));
    tabs.append(b);
  });
  show(0);
})();
