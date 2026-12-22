// khpdf home page: the before/after examples and the install chip's copy button.
// Example text is real output on public PDFs: Poppler's pdftotext vs khpdf, same page.

const EXAMPLES = [
  {
    tab: "World Bank",
    title: "World Bank 2016, made in Word",
    word: "ក្រប",
    before: "ការររៀបចំត្រកបខ័ណឌត្ររប់ត្ររងបរ ិសាាន និងសងគរ\nសត្រាប់ររត្រាងត្ររប់ត្ររងាននិ័័គរត្រះមរននតរាគ",
    after: "ការរៀបចំក្របខ័ណ្ឌគ្រប់គ្រងបរិស្ថាន និងសង្គម\nសម្រាប់គម្រោងគ្រប់គ្រងហានិភ័យគ្រោះមហន្តរាយ",
    why: "<b>Made in Word with Khmer OS fonts.</b> Word gives each glyph one label, and here the pre-base <span class='kh'>្រ</span> glyph is labelled <span class='kh'>ត្រ</span>, so it reads that way on every page. khpdf reads the embedded font instead.",
  },
  {
    tab: "UNDP 2024",
    title: "UNDP 2024, made in InDesign",
    word: "ភាព",
    before: "ទិ ិដ្ឋឋភាាពទូូ ទៅ�ៅ\nកាារអភិិវឌ្ឍឍមនុុស្សស គឺឺកាារផ្តោ�ោ�តលើ�ើមនុុស្សស",
    after: "ទិដ្ឋភាពទូទៅ\nការអភិវឌ្ឍមនុស្ស គឺការផ្តោតលើមនុស្ស",
    why: "<b>Made in InDesign.</b> Letters such as <span class='kh'>ភា</span> are drawn as one combined glyph plus an invisible placeholder that repeats the vowel. khpdf drops the repeats.",
  },
  {
    tab: "ILO (Limon)",
    title: "ILO manual, Limon font",
    word: "កថា",
    before: "GarmÖkfa\nesckþIEføgGMNrKuN",
    after: "អារម្ភកថា\nសេចក្តីថ្លែងអំណរគុណ",
    mono: true,
    why: "<b>Typed in the Limon legacy font.</b> The text is stored as Latin letters that only look Khmer on screen, split across several font copies. khpdf joins and decodes them.",
  },
  {
    tab: "ADB 2014",
    title: "ADB 2014, stripped font",
    word: "ទាញ",
    before: "ប្រពេសកម្ពុជា (១៧ ធ្នូ ២០១៤)\nប្រពេសពនេះ អាតទញប្រពោជន៍េីសហគម្ន៍ពសដ្ាកិតចអាស៊ាន (AEC)",
    after: "ប្រទេសកម្ពុជា (១៧ ធ្នូ ២០១៤)\nប្រទេសនេះ អាចទាញប្រយោជន៍ពីសហគមន៍សេដ្ឋកិច្ចអាស៊ាន (AEC)",
    why: "<b>A font copy lost its tables.</b> The embedded font dropped <span class='kh'>្</span> and <span class='kh'>ា</span> from its character map. khpdf works them out from the font's own letter-combining rules.",
  },
];

(function () {
  document.querySelectorAll("[data-copy]").forEach((btn) =>
    btn.addEventListener("click", async () => {
      const text = document.querySelector(btn.dataset.copy).textContent;
      try { await navigator.clipboard.writeText(text); btn.textContent = "Copied"; }
      catch (e) { btn.textContent = "Select it"; }
      setTimeout(() => (btn.textContent = "Copy"), 1400);
    }),
  );

  // The figure: every example is laid out in the same grid cell, so its height never jumps.
  // The progress bar's CSS animation is the timer; when it ends, the next example shows.
  const $ = (id) => document.getElementById(id);
  const tabs = $("ex-tabs");
  if (!tabs) return;
  const fig = $("examples"), bar = $("ex-bar"), play = $("ex-play");
  let current = 0;

  const setAuto = (on) => {
    fig.classList.toggle("auto", on);
    play.textContent = on ? "pause" : "play";
    play.setAttribute("aria-label", on ? "Pause the examples" : "Play the examples");
  };
  const show = (i) => {
    current = i;
    $("ex-no").textContent = "fig. " + (i + 1);
    $("ex-title").textContent = EXAMPLES[i].title;
    [...tabs.children].forEach((b, n) => {
      b.setAttribute("aria-selected", n === i);
      b.tabIndex = n === i ? 0 : -1;
    });
    [...$("ex-body").children].forEach((p, n) => p.classList.toggle("on", n === i));
    bar.style.animation = "none";     // restart the timer
    void bar.offsetWidth;
    bar.style.animation = "";
  };

  EXAMPLES.forEach((ex, i) => {
    const b = document.createElement("button");
    b.type = "button";
    b.id = "ex-tab-" + i;
    b.setAttribute("role", "tab");
    b.setAttribute("aria-controls", "ex-panel-" + i);
    b.innerHTML = '<span class="thumb" lang="km" aria-hidden="true"></span><span class="name"></span>';
    b.firstChild.textContent = ex.word;
    b.lastChild.textContent = ex.tab;
    b.addEventListener("click", () => { setAuto(false); show(i); });
    tabs.append(b);

    const p = document.createElement("div");
    p.className = "slide";
    p.id = "ex-panel-" + i;
    p.setAttribute("role", "tabpanel");
    p.setAttribute("aria-labelledby", b.id);
    p.innerHTML =
      '<div class="out bad"><small>pdftotext</small><div class="txt"></div></div>' +
      '<div class="out good"><small>khpdf</small><div class="scan"><div class="txt" lang="km"></div></div></div>' +
      '<div class="reason"></div>';
    const [before, after] = p.querySelectorAll(".txt");
    before.textContent = ex.before;
    before.classList.toggle("mono", !!ex.mono);
    after.textContent = ex.after;
    p.querySelector(".reason").innerHTML = ex.why;
    $("ex-body").append(p);
  });

  tabs.addEventListener("keydown", (e) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    setAuto(false);
    show((current + step + EXAMPLES.length) % EXAMPLES.length);
    tabs.children[current].focus();
  });
  bar.addEventListener("animationend", () => show((current + 1) % EXAMPLES.length));
  play.addEventListener("click", () => setAuto(!fig.classList.contains("auto")));

  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  play.hidden = still;
  setAuto(!still);
  show(0);
})();
