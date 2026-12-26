"use strict";
/* GPX Eval front end. Talks to the local program, or, in an exported page,
   reads everything from window.GPX_DATA. */

const STATIC = window.GPX_DATA || null;
const $ = id => document.getElementById(id);
const el = (tag, props = {}, ...kids) => {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") n.className = v;
    else if (k.startsWith("on")) n.addEventListener(k.slice(2), v);
    else if (v === true) n.setAttribute(k, "");
    else if (v !== false && v != null) n.setAttribute(k, v);
  }
  n.append(...kids.flat().filter(k => k != null && k !== false));
  return n;
};
const cssVar = n => getComputedStyle(document.documentElement).getPropertyValue(n).trim();
const clamp = (v, a, b) => Math.min(b, Math.max(a, v));

/* ---------- language ---------- */
// The English text is the key. Works on plain strings, tr("Stops"), and on
// templates, tr`Stop at ${x}`, whose key is "Stop at {0}".
const L = { code: "en", strings: {}, choice: null };
function tr(text, ...values) {
  const key = Array.isArray(text) ? text.reduce((a, b, i) => `${a}{${i - 1}}${b}`) : text;
  const out = L.strings[key] ?? key;
  return values.length ? out.replace(/\{(\d+)\}/g, (m, i) => values[i] ?? m) : out;
}
/** For counted things: `forms` holds the key for one, a few and many. */
function plural(n, forms) {
  const p = new Intl.PluralRules(L.code).select(n);
  return tr(forms[p === "one" ? 0 : p === "few" ? 1 : 2]).replace("{0}", n);
}
/** Errors arrive as "file.gpx: reason: detail". */
const trError = text => text.split(": ").map(p => tr(p)).join(": ");
/** A number with the decimal sign of the language. */
const num = (v, d) => { const x = d == null ? String(v) : v.toFixed(d); return L.code === "en" ? x : x.replace(".", ","); };
/** Translates the fixed texts of the page once, before anything is shown. */
function translatePage() {
  document.documentElement.lang = L.code;
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (w.nextNode()) { const n = w.currentNode, k = n.data.trim(); if (k && !n.parentElement.closest("script, [data-own]")) n.data = n.data.replace(k, () => tr(k)); }
  for (const a of ["title", "aria-label", "placeholder"]) for (const n of document.querySelectorAll(`[${a}]`)) n.setAttribute(a, tr(n.getAttribute(a)));
}

const prefs = {
  get(k, d) { try { return localStorage.getItem("gpx-" + k) ?? d; } catch { return d; } },
  set(k, v) { try { localStorage.setItem("gpx-" + k, v); } catch { /* not available */ } },
};

const S = {
  tracks: [], units: "metric", options: null,
  cur: null,            // full analysis of the open track
  id: null, tab: "summary",
  colour: prefs.get("colour", "grade"),
  second: prefs.get("second", "speed"),
  axis: "x",
  hover: null,          // index into the series
  sel: null,            // [i, j] selected section
  play: null,
};

/* ---------- formatting ---------- */
const metric = () => S.units === "metric";
const F = {
  dist(m, d) { if (metric()) return m < 1000 && d == null ? `${Math.round(m)} m` : `${num(m / 1000, d ?? (m < 1e5 ? 2 : 1))} km`; return `${num(m / 1609.344, d ?? 2)} mi`; },
  ele(m) { return metric() ? `${Math.round(m)} m` : `${Math.round(m * 3.28084)} ft`; },
  speed(v) { return metric() ? `${num(v * 3.6, 1)} ${tr("km/h")}` : `${num(v * 2.236936, 1)} mph`; },
  pace(v) { if (!(v > 0.05)) return "–"; const s = Math.round((metric() ? 1000 : 1609.344) / v); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")} min/${metric() ? "km" : "mi"}`; },
  dur(s) { s = Math.round(s); const h = Math.floor(s / 3600), m = String(Math.floor(s / 60) % 60), x = String(s % 60).padStart(2, "0"); return h ? `${h}:${m.padStart(2, "0")}:${x}` : `${m}:${x}`; },
  hm(s) { const m = Math.round(s / 60); return m < 60 ? `${m} min` : tr`${Math.floor(m / 60)} h ${String(m % 60).padStart(2, "0")}`.replaceAll(" ", "\u00a0"); },
  pct(v, d = 0) { return `${num(v * 100, d).replace("-", "−")} %`; },
  temp(c) { return metric() ? c : c * 1.8 + 32; },
  tempUnit(c) { return `${Math.round(F.temp(c))} ${metric() ? "°C" : "°F"}`; },
  clock(t, o) { return new Date((t + o) * 1000).toISOString().slice(11, 16); },
  date(t, o, long) { return new Date((t + o) * 1000).toLocaleDateString(L.code === "en" ? "en-GB" : L.code, { timeZone: "UTC", day: "numeric", month: long ? "long" : "short", year: "numeric", ...(long ? { weekday: "long" } : {}) }); },
};
const unitFormat = {
  duration: F.dur, distance: v => F.dist(v), elevation: F.ele, speed: F.speed, pace: F.pace,
  vam: v => metric() ? `${Math.round(v)} ${tr("m/h")}` : `${Math.round(v * 3.28084)} ${tr("ft/h")}`, percent: v => `${Math.round(v)} %`, rise: v => metric() ? `${Math.round(v)} m/km` : `${Math.round(v * 5.28)} ft/mi`, deg_km: v => metric() ? `${Math.round(v)}°/km` : `${Math.round(v * 1.609344)}°/mi`,
};
const LABEL = { hiking: "Hiking", running: "Running", cycling: "Cycling", mtb: "Mountain biking" };
const onFoot = a => a === "hiking" || a === "running";
const blaze = a => el("i", { class: `blaze ${a}`, title: tr(LABEL[a]) });

/* ---------- talking to the program ---------- */
async function api(path, body, headers) {
  const r = await fetch("/api/" + path, body === undefined ? {} : { method: "POST", body: body instanceof Blob ? body : JSON.stringify(body), headers });
  const j = await r.json().catch(() => ({ error: tr("The program sent an answer that could not be read.") }));
  if (!r.ok) throw new Error(j.error ? trError(j.error) : `HTTP ${r.status}`);
  return j;
}
let toastTimer;
function toast(text, ms = 5000) {
  const t = $("toast"); t.textContent = text; t.hidden = false;
  clearTimeout(toastTimer); toastTimer = setTimeout(() => (t.hidden = true), ms);
}
const guard = f => async (...a) => {
  try { return await f(...a); } catch (e) {
    toast(e instanceof TypeError && !STATIC ? tr("GPX Eval is not running any more. Please start it again.") : e.message, 9000);
  }
};

/* ---------- library ---------- */
function applyOverview(o) { S.tracks = o.tracks; S.units = o.units; S.options = o.options; L.choice = o.lang_choice; }

function renderLibrary() {
  const f = $("filter-activity"), kinds = [...new Set(S.tracks.map(t => t.activity))];
  const keep = kinds.includes(f.value) ? f.value : "";
  f.replaceChildren(el("option", { value: "" }, tr("All activities")), ...kinds.map(k => el("option", { value: k }, tr(LABEL[k]))));
  f.value = keep;
  const key = {
    date: t => -(t.start ?? -1e12), distance: t => -t.summary.distance, ascent: t => -(t.summary.ascent ?? 0),
    speed: t => -(t.summary.avg_speed ?? 0), name: null,
  }[$("sort").value];
  const list = S.tracks.filter(t => !keep || t.activity === keep)
    .sort(key ? (a, b) => key(a) - key(b) : (a, b) => a.name.localeCompare(b.name, L.code, { numeric: true }));
  $("tracks").replaceChildren(...list.map(t => el("li", {},
    el("button", { class: "pick", "aria-current": String(t.id === S.id), onclick: guard(() => openTrack(t.id)), title: t.file },
      blaze(t.activity), el("b", {}, t.name),
      el("span", {}, t.start != null ? F.date(t.start, t.utc_offset) : tr("No date")),
      el("span", {}, `${F.dist(t.summary.distance, 1)}${t.summary.ascent != null ? ", " + tr`${F.ele(t.summary.ascent)} up` : ""}${t.summary.moving ? `, ${F.hm(t.summary.moving)}` : ""}`)),
    !STATIC && el("button", { class: "remove", title: tr("Take off the list. The file stays where it is."), "aria-label": tr`Take ${t.name} off the list`, onclick: guard(() => removeTrack(t.id)) }, "×"))));
  const sum = k => list.reduce((s, t) => s + (t.summary[k] || 0), 0);
  $("totals").replaceChildren(el("b", {}, plural(list.length, ["{0} activity", "{0} activities (few)", "{0} activities"])), el("br"), tr`${F.dist(sum("distance"), 0)}, ${F.ele(sum("ascent"))} of ascent, ${F.hm(sum("moving"))} on the move`);
  $("empty").hidden = S.tracks.length > 0;
}

async function openTrack(id, keepView) {
  stopReplay();
  const a = STATIC ? STATIC.tracks[id] : await api("track/" + id);
  // Charts scale every value by a factor, which does not work for °F.
  if (!metric() && a.series.temp.length && !a.inF) { a.series.temp = a.series.temp.map(F.temp); a.inF = true; }
  S.id = id; S.cur = a; S.hover = null;
  if (!keepView) S.sel = null;
  document.title = `${a.name} – GPX Eval`;
  fillChoices();
  renderLibrary(); renderDetails(); drawTrack(!keepView); drawChart(); renderSection(); readout();
}

async function removeTrack(id) {
  await api("remove/" + id, {});
  applyOverview(await api("tracks"));
  if (S.id === id) { S.id = S.cur = null; if (S.tracks[0]) return openTrack(S.tracks[0].id); }
  renderLibrary();
}

const toastBad = bad => toast(bad.length === 1 ? bad[0] : tr`Files that could not be read: ${bad.length}. The first: ${bad[0]}`, 9000);
async function addFiles(files) {
  const list = [...files].filter(f => /\.gpx$/i.test(f.name));
  if (!list.length) return toast(tr("There are no GPX files among these."));
  let last = null; const bad = [];
  for (const [i, f] of list.entries()) {
    if (list.length > 3) toast(tr`Reading ${i + 1} of ${list.length}`);
    try { last = (await api("upload", f, { "X-File-Name": encodeURIComponent(f.name) })).id; }
    catch (e) { if (e instanceof TypeError) throw e; bad.push(e.message); }
  }
  applyOverview(await api("tracks"));
  if (last != null) await openTrack(last); else renderLibrary();
  if (bad.length) toastBad(bad);
  else toast(plural(list.length, ["{0} file added", "{0} files added (few)", "{0} files added"]), 2500);
}

/* ---------- details ---------- */
const TABS = { summary: "Summary", splits: "Splits", hills: "Hills", effort: "Effort", ground: "Ground" };

function renderDetails() {
  const a = S.cur, s = a.summary, box = $("details");
  const forced = a.activity !== a.detection.activity;
  const auto = tr`${tr(LABEL[a.detection.activity])}, detected`;
  const pick = el("select", { "aria-label": tr("Activity"), disabled: !!STATIC, onchange: guard(async e => {
    await api("activity/" + S.id, { activity: e.target.value || null });
    applyOverview(await api("tracks")); await openTrack(S.id, true);
  }) }, el("option", { value: "" }, auto), ...Object.entries(LABEL).map(([k, v]) => el("option", { value: k }, tr(v))));
  pick.value = forced ? a.activity : "";
  const big = v => { const m = /^(.*\d)(\s?\D+)$/.exec(v); return m ? [m[1], el("small", {}, m[2])] : [v]; };
  const cell = (k, v, note) => el("div", {}, el("dt", {}, tr(k)), el("dd", {}, big(v)), note && el("p", {}, note));
  const slow = onFoot(a.activity);
  const scroll = box.scrollTop, same = box.dataset.id === String(S.id);
  box.dataset.id = S.id;
  box.replaceChildren(...[
    el("h2", {}, a.name),
    el("p", { class: "when" }, a.start != null ? `${F.date(a.start, a.utc_offset, true)}, ${tr`${F.clock(a.start, a.utc_offset)} to ${F.clock(a.end, a.utc_offset)}`}` : tr("No date in the file")),
    el("div", { class: "kind" }, blaze(a.activity), pick),
    el("details", { class: "why" }, el("summary", {}, tr`Why this activity? ${Math.round(a.detection.confidence * 100)} % sure`),
      el("ul", {}, a.detection.evidence.map(e => el("li", {}, blaze(e.toward), el("span", {}, el("b", {}, tr(LABEL[e.toward])), ": " + e.text))))),
    a.detection.warning && el("p", { class: "warn" }, a.detection.warning),
    el("dl", { class: "main" },
      cell("Distance", F.dist(s.distance), s.is_loop ? tr("Round trip") : tr`Finish is ${F.dist(s.start_end)} from the start`),
      s.moving != null && cell("Moving time", F.dur(s.moving), tr`${F.dur(s.elapsed)} in total`),
      s.ascent != null && cell("Ascent", F.ele(s.ascent), tr`${F.ele(s.descent)} descent`),
      s.avg_speed != null && cell(slow ? "Pace" : "Average speed", slow ? F.pace(s.avg_speed) : F.speed(s.avg_speed), slow ? F.speed(s.avg_speed) : tr`${F.speed(s.max_speed)} at most`)),
    el("div", { role: "tablist" }, Object.entries(TABS).map(([k, v]) => el("button", { role: "tab", id: "tab-" + k, "aria-selected": String(k === S.tab), "aria-controls": "panel-" + k, onclick: () => { S.tab = k; renderDetails(); $("tab-" + k).focus(); } }, tr(v)))),
    ...Object.keys(TABS).map(k => el("div", { role: "tabpanel", id: "panel-" + k, "aria-labelledby": "tab-" + k, hidden: k !== S.tab }, PANEL[k](a))),
  ].filter(Boolean));
  box.scrollTop = same ? scroll : 0;
}

const row = (k, v, note) => el("div", {}, el("dt", {}, tr(k)), el("dd", {}, v), note && el("p", {}, tr(note)));
const none = text => el("p", { class: "note" }, tr(text));
function table(head, rows) {
  return el("table", {}, el("thead", {}, el("tr", {}, head.map(h => el("th", { scope: "col" }, tr(h))))), el("tbody", {}, rows));
}
const goRow = (from, to, cells, cls = "") => el("tr", { class: "go " + cls, title: tr("Show this section"), onclick: () => selectRange(from, to) }, cells.map(c => el("td", {}, c ?? "–")));
function bars(items, total) {
  const max = Math.max(...items.map(i => i.v), 1e-9);
  return el("div", { class: "bars" }, items.flatMap(i => [
    el("span", {}, i.label),
    el("div", { title: `${i.label}: ${i.text}` }, el("i", { style: `width:${100 * i.v / max}%;background:${i.colour || "var(--s1)"}` })),
    el("span", {}, i.text, total ? ` (${Math.round(100 * i.v / total)} %)` : "")]));
}

const PANEL = {
  summary(a) {
    const s = a.summary, off = a.utc_offset, out = [];
    const r = [];
    if (a.difficulty) r.push(row("Difficulty", a.difficulty.label, tr`${Math.round(a.difficulty.score)} points. ${a.difficulty.method}.`));
    for (const f of a.facts) r.push(row(f.label, (unitFormat[f.unit] || String)(f.value), f.note));
    if (s.max_speed != null && onFoot(a.activity)) r.push(row("Top speed", F.speed(s.max_speed)));
    if (s.avg_speed_elapsed != null) r.push(row("Average with stops", F.speed(s.avg_speed_elapsed)));
    if (s.min_ele != null) r.push(row("Lowest and highest point", `${F.ele(s.min_ele)}, ${F.ele(s.max_ele)}`));
    if (s.max_grade != null) r.push(row(metric() ? "Steepest 100 m" : "Steepest 330 ft", tr`${F.pct(s.max_grade)} up, ${F.pct(-s.min_grade)} down`));
    if (a.temperature) r.push(row("Temperature", tr`${Math.round(F.temp(a.temperature.min))} to ${F.tempUnit(a.temperature.max)}`));
    if (a.sun) {
      const m = a.sun.margin;
      r.push(row("Sunrise and sunset", `${F.clock(a.sun.sunrise, off)}, ${F.clock(a.sun.sunset, off)}`,
        m >= 0 ? tr`Finished ${F.hm(m)} before sunset.` : tr`Finished ${F.hm(-m)} after sunset.`));
    }
    out.push(el("dl", { class: "rows" }, r));
    out.push(el("h3", {}, tr("Export")), el("div", { class: "export" },
      !STATIC && el("button", { onclick: () => download("html/" + S.id) }, tr("Web page")),
      !STATIC && el("button", { onclick: () => download("json/" + S.id) }, "JSON"),
      !STATIC && el("button", { onclick: () => download("csv") }, tr("Table of all activities")),
      el("button", { onclick: () => window.print() }, tr("Print"))));
    return out;
  },

  splits(a) {
    const foot = onFoot(a.activity), timed = a.start != null, unit = metric() ? 1000 : 1609.344;
    const v = x => x.moving ? (x.to - x.from) / x.moving : 0;
    const full = a.splits.filter(x => x.to - x.from > 0.95 * unit), top = Math.max(...full.map(v), 0);
    const out = [table([metric() ? "km" : "mi", timed && (foot ? "Pace" : "Speed"), timed && "", "Up", "Down", a.heart && "HR"].filter(h => h !== false && h != null),
      a.splits.map(x => goRow(x.from, x.to, [
        num(x.to / unit, Math.abs(x.to / unit - Math.round(x.to / unit)) < 0.005 ? 0 : 2),
        ...(timed ? [foot ? F.pace(v(x)).replace(/ .*/, "") : num(v(x) * (metric() ? 3.6 : 2.236936), 1),
          el("span", { class: "bar", style: `width:${Math.round(60 * clamp(v(x) / (top || 1), 0, 1))}px` })] : []),
        x.ascent != null ? F.ele(x.ascent) : null, x.descent != null ? F.ele(x.descent) : null,
        ...(a.heart ? [x.hr ? Math.round(x.hr) : null] : []),
      ], v(x) === top && top ? "best" : "")))];
    if (a.efforts.length) out.push(el("h3", {}, tr("Fastest stretches")),
      table(["Length", "Time", foot ? "Pace" : "Speed", "Starts at"], a.efforts.map(e => goRow(e.from, e.from + e.distance,
        [F.dist(e.distance, e.distance % 1000 ? 1 : 0), F.dur(e.time), foot ? F.pace(e.distance / e.time) : F.speed(e.distance / e.time), F.dist(e.from, 1)]))),
      none("Stops count in these times."));
    if (a.stops.length) out.push(el("h3", {}, tr("Stops")), table(["At", "From", "Length"], a.stops.map(x => el("tr", { class: "go", onclick: () => map && map.easeTo({ center: [x.lon, x.lat], zoom: Math.max(map.getZoom(), 15) }) },
      el("td", {}, F.dist(x.at, 1)), el("td", {}, F.clock(x.start, a.utc_offset)), el("td", {}, F.dur(x.duration))))));
    return out;
  },

  hills(a) {
    if (a.summary.ascent == null) return none("The file has no elevation data.");
    const wheels = !onFoot(a.activity);
    const t = (list, up) => list.length ? table(["Start", "Length", up ? "Up" : "Down", "Avg", "Max", list.some(c => c.moving) && "Time", up && list.some(c => c.vam) && (metric() ? "m/h" : "ft/h"), up && wheels && "Cat"].filter(Boolean),
      list.map(c => goRow(c.from, c.to, [F.dist(c.from, 1), F.dist(c.to - c.from, 1), F.ele(c.height), F.pct(c.grade, 1), F.pct(c.max_grade),
        ...(list.some(x => x.moving) ? [c.moving ? F.dur(c.moving) : null] : []),
        ...(up && list.some(x => x.vam) ? [c.vam ? Math.round(c.vam * (metric() ? 1 : 3.28084)) : null] : []),
        ...(up && wheels ? [c.category ?? ""] : [])]))) : none(up ? "No climb worth listing." : "No descent worth listing.");
    const timed = a.start != null;
    return [el("h3", {}, tr("Climbs")), t(a.climbs, true), el("h3", {}, tr("Descents")), t(a.descents, false),
      el("h3", {}, tr("Gradients")), bars(a.grades.filter(g => g.distance > 0).map(g => ({
        label: g.label, v: g.distance, colour: gradeColour(g.grade),
        text: timed && g.moving > 0 ? tr`${F.dist(g.distance, 1)} at ${F.speed(g.distance / g.moving)}` : F.dist(g.distance, 1),
      })))];
  },

  effort(a) {
    const out = [], r = [];
    if (a.kcal != null) r.push(row("Energy", `${Math.round(a.kcal)} kcal`, a.power_measured ? "From your power meter." : "Estimate from weight, distance, gradient and speed. Expect an error of 20 % or so."));
    if (a.avg_power != null) r.push(row("Average power", `${Math.round(a.avg_power)} W`, a.power_measured ? "Measured, while moving." : "Estimate without wind, while moving."));
    if (a.cadence) r.push(row("Cadence", `${Math.round(a.cadence.avg)} ${tr("rpm")}`, tr`${Math.round(a.cadence.max)} at most`));
    if (a.heart) r.push(row("Heart rate", `${Math.round(a.heart.stats.avg)} ${tr("bpm")}`, tr`${Math.round(a.heart.stats.max)} at most, ${Math.round(a.heart.stats.min)} at least`));
    if (r.length) out.push(el("dl", { class: "rows" }, r));
    if (!STATIC && a.kcal != null && !a.power_measured) {
      const w = k => metric() ? `${num(+S.options[k].toFixed(1))} kg` : `${num(+(S.options[k] / 0.45359237).toFixed(1))} lb`;
      out.push(el("p", { class: "note" }, !onFoot(a.activity) ? tr`Worked out for a body weight of ${w("weight")} and a bike of ${w("bike_weight")}.`
        : a.activity === "hiking" ? tr`Worked out for a body weight of ${w("weight")} and a backpack of ${w("pack_weight")}.` : tr`Worked out for a body weight of ${w("weight")}.`),
        el("button", { onclick: openSettings }, tr("Change weights")));
    }
    if (a.heart) out.push(el("h3", {}, tr("Heart rate zones")),
      bars(a.heart.zones.map((z, i) => ({ label: z.label, v: z.seconds, text: F.dur(z.seconds), colour: SEQ[i + 1] })), a.heart.zones.reduce((s, z) => s + z.seconds, 0)),
      none(a.heart.max_guessed ? tr`Based on ${Math.round(a.heart.max_hr)} bpm, the highest value in this file. Enter your real maximum in the settings for correct zones.` : tr`Based on your maximum of ${Math.round(a.heart.max_hr)} bpm.`));
    else out.push(none("The file has no heart rate data."));
    return out;
  },

  ground(a) {
    const out = [], q = a.quality;
    out.push(el("h3", {}, tr("What you travelled on")));
    if (a.surface) {
      const f = a.surface, tot = a.summary.distance, item = c => (x, i) => ({ label: x.label, v: x.distance, text: F.dist(x.distance, 1), colour: c && c[i] });
      out.push(bars(f.surfaces.map(item(surfaceColours())).filter(x => x.v > 0), tot),
        el("h3", {}, tr("Kind of way")), bars(f.ways.map(item()), tot));
      if (f.sac.length) out.push(el("h3", {}, tr("Hiking difficulty")), bars(f.sac.map(item())), none("SAC scale, where OpenStreetMap has it."));
      if (f.mtb.length) out.push(el("h3", {}, tr("Trail difficulty")), bars(f.mtb.map(item())), none("Singletrail scale, S0 easy to S6 extreme, where OpenStreetMap has it."));
      out.push(none("From OpenStreetMap. Where no surface is recorded, it is judged by the kind of way."));
    }
    if (!STATIC) out.push(el("p", { class: "note" }, a.surface ? "" : tr("Look up surfaces, tracks and paths in OpenStreetMap. This sends the course of the route to overpass-api.de and also makes telling road from mountain bike more reliable.")),
      el("button", { onclick: guard(lookUpSurface) }, tr(a.surface ? "Look up again" : "Look up the ground")));
    else if (!a.surface) out.push(none("Not looked up."));
    out.push(el("h3", {}, tr("Recording")), el("dl", { class: "rows" },
      row("Points", String(q.points), q.interval_s ? tr`One every ${num(q.interval_s, q.interval_s % 1 ? 1 : 0)} s. Gaps longer than a minute: ${q.gaps}.` : null),
      row("Removed as faulty", String(q.dropped + q.spikes)),
      row("Distance before cleaning", F.dist(q.raw_distance), "Includes position jitter while standing."),
      q.ele_noise != null && row("Elevation noise", metric() ? `±${num(q.ele_noise, 1)} m` : `±${num(q.ele_noise * 3.28084, 1)} ft`, tr`Above ${metric() ? "2 m" : "7 ft"}, choose high smoothing in the settings.`),
      a.creator && row("Recorded with", a.creator)));
    return out;
  },
};
const download = path => { const l = el("a", { href: "/api/" + path, download: "" }); document.body.append(l); l.click(); l.remove(); };

/* ---------- surface lookup ---------- */
function simplify(lat, lon, tol) {
  const k = 111195, c = Math.cos(lat[0] * Math.PI / 180), n = lat.length, keep = new Uint8Array(n), st = [[0, n - 1]];
  keep[0] = keep[n - 1] = 1;
  while (st.length) {
    const [a, b] = st.pop(), dx = (lon[b] - lon[a]) * c, dy = lat[b] - lat[a], l = dx * dx + dy * dy; let m = 0, mi = 0;
    for (let i = a + 1; i < b; i++) {
      const px = (lon[i] - lon[a]) * c, py = lat[i] - lat[a], t = l ? clamp((px * dx + py * dy) / l, 0, 1) : 0, d = Math.hypot(px - t * dx, py - t * dy) * k;
      if (d > m) { m = d; mi = i; }
    }
    if (m > tol) { keep[mi] = 1; st.push([a, mi], [mi, b]); }
  }
  return [...keep.keys()].filter(i => keep[i]);
}
async function lookUpSurface(ev) {
  const b = ev.target, id = S.id, s = S.cur.series; b.disabled = true; b.textContent = tr("Asking OpenStreetMap");
  try {
    let tol = 8, idx = simplify(s.lat, s.lon, tol);
    while (idx.length > 700) idx = simplify(s.lat, s.lon, tol *= 1.5);
    const line = idx.map(i => `${s.lat[i].toFixed(5)},${s.lon[i].toFixed(5)}`).join(",");
    const query = `[out:json][timeout:90];way(around:${Math.ceil(20 + tol)},${line})[highway];out tags geom;`;
    let text = null;
    for (const u of ["https://overpass-api.de/api/interpreter", "https://overpass.private.coffee/api/interpreter"]) {
      try { const r = await fetch(u, { method: "POST", body: new URLSearchParams({ data: query }) }); if (r.ok) { text = await r.text(); break; } } catch { /* try the next one */ }
    }
    if (!text) throw new Error(tr("OpenStreetMap’s query service is busy or cannot be reached. Please try again in a minute."));
    await api("surface/" + id, new Blob([text]));
    applyOverview(await api("tracks"));
    if (S.id === id) { S.colour = "surface"; await openTrack(id, true); } else renderLibrary();
  } finally { if (b.isConnected) { b.disabled = false; b.textContent = tr("Look up the ground"); } }
}

/* ---------- colours ---------- */
const SEQ = ["#d6e6fb", "#a9cbf5", "#78abec", "#4889dd", "#2467bf", "#174a91", "#0e2f61"];
// Blue downhill, grey on the flat, orange to red uphill.
const GRADES = [[-0.15, "#174a91"], [-0.10, "#2467bf"], [-0.06, "#4889dd"], [-0.03, "#94bbee"], [0.03, "#c3c8c6"], [0.06, "#f5b183"], [0.10, "#ea7a35"], [0.15, "#c94a17"], [Infinity, "#83260c"]];
const gradeColour = g => GRADES.find(x => g < x[0])[1];
const surfaceColours = () => [cssVar("--s1"), cssVar("--s2"), cssVar("--s3"), cssVar("--none")];
const SURFACES = ["Paved", "Gravel", "Natural ground", "Not mapped"];

const METRICS = {
  speed: { label: "Speed", f: F.speed, k: () => metric() ? 3.6 : 2.236936, unit: () => metric() ? tr("km/h") : "mph" },
  grade: { label: "Gradient", f: v => F.pct(v), k: () => 100, unit: () => "%" },
  hr: { label: "Heart rate", f: v => `${Math.round(v)} ${tr("bpm")}`, k: () => 1, unit: () => tr("bpm") },
  cad: { label: "Cadence", f: v => `${Math.round(v)} ${tr("rpm")}`, k: () => 1, unit: () => tr("rpm") },
  power: { label: "Power", f: v => `${Math.round(v)} W`, k: () => 1, unit: () => "W" },
  temp: { label: "Temperature", f: v => `${Math.round(v)} ${metric() ? "°C" : "°F"}`, k: () => 1, unit: () => metric() ? "°C" : "°F" },
};

/** Colour class per series node, the palette, and the legend. */
function colouring() {
  const s = S.cur.series, m = S.colour, n = s.x.length;
  if (m === "grade" && s.grade.length) {
    const pal = GRADES.map(g => g[1]);
    return { cls: s.grade.map(g => GRADES.findIndex(x => g < x[0])), pal, legend: pal.map((c, i) => [c, [tr`below ${"−15"}`, tr`${"−15"} to ${"−10"}`, tr`${"−10"} to ${"−6"}`, tr`${"−6"} to ${"−3"}`, tr("flat"), tr`${3} to ${6}`, tr`${6} to ${10}`, tr`${10} to ${15}`, tr`above ${"15 %"}`][i]]) };
  }
  if (m === "surface" && s.surface.length) return { cls: s.surface, pal: surfaceColours(), words: true, legend: surfaceColours().map((c, i) => [c, tr(SURFACES[i])]).filter((_, i) => s.surface.includes(i)) };
  const vals = m === "ele" ? s.ele : METRICS[m] && s[m];
  if (vals && vals.length) {
    const o = [...vals].sort((a, b) => a - b), lo = o[Math.floor(n * 0.02)], hi = o[Math.floor(n * 0.98)], w = (hi - lo) / SEQ.length || 1;
    const k = m === "ele" ? (metric() ? 1 : 3.28084) : METRICS[m].k(), u = m === "ele" ? (metric() ? "m" : "ft") : METRICS[m].unit();
    return { cls: vals.map(v => clamp(Math.floor((v - lo) / w), 0, SEQ.length - 1)), pal: SEQ, legend: SEQ.map((c, i) => [c, `${num((lo + (i + 0.5) * w) * k, w * k < 1.5 ? 1 : 0)}${i === SEQ.length - 1 ? " " + u : ""}`]) };
  }
  return { cls: new Uint8Array(n), pal: [cssVar("--trail")], legend: null };
}

function fillChoices() {
  const s = S.cur.series, has = k => s[k] && s[k].length;
  const c = [["plain", "One colour"], has("grade") && ["grade", "Gradient"], has("ele") && ["ele", "Elevation"], ...Object.entries(METRICS).filter(([k]) => k !== "grade" && has(k)).map(([k, m]) => [k, m.label]), has("surface") && ["surface", "Surface"]].filter(Boolean);
  const set = (box, list, val, dflt) => { box.replaceChildren(...list.map(([v, l]) => el("option", { value: v }, tr(l)))); box.value = list.some(x => x[0] === val) ? val : dflt; return box.value; };
  set($("colour"), c, S.colour, "plain");
  const b = Object.entries(METRICS).filter(([k]) => has(k)).map(([k, m]) => [k, m.label]);
  set($("second"), [...b, ["", "nothing"]], S.second, b[0]?.[0] ?? "");
  const timed = s.t.length > 0;
  for (const o of $("axis").options) o.disabled = o.value !== "x" && !timed;
  if (!timed) S.axis = "x";
  $("axis").value = S.axis;
  $("play").disabled = $("play-speed").disabled = !timed;
}

/* ---------- map ---------- */
const OSM = '© <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener">OpenStreetMap</a>';
const IGN = '© <a href="https://www.ign.es" target="_blank" rel="noopener">Instituto Geográfico Nacional</a>';
const wmts = (svc, layer) => [`https://www.ign.es/wmts/${svc}?layer=${layer}&style=default&tilematrixset=GoogleMapsCompatible&Service=WMTS&Request=GetTile&Version=1.0.0&Format=image/jpeg&TileMatrix={z}&TileCol={x}&TileRow={y}`];
const BASES = {
  topo: { label: "Topographic", tiles: ["a", "b", "c"].map(s => `https://${s}.tile.opentopomap.org/{z}/{x}/{y}.png`), max: 17, by: () => tr`Map data ${OSM}, SRTM. Map style ${'© <a href="https://opentopomap.org" target="_blank" rel="noopener">OpenTopoMap</a> (CC-BY-SA)'}`, contours: true },
  cyclosm: { label: "Cycling", tiles: ["a", "b", "c"].map(s => `https://${s}.tile-cyclosm.openstreetmap.fr/cyclosm/{z}/{x}/{y}.png`), max: 19, by: () => tr`Map data ${OSM}. Map style ${'<a href="https://www.cyclosm.org" target="_blank" rel="noopener">CyclOSM</a>'}, hosted by OpenStreetMap France` },
  osm: { label: "OpenStreetMap", tiles: ["https://tile.openstreetmap.org/{z}/{x}/{y}.png"], max: 19, by: OSM },
  mtn: { label: "Spain, IGN topographic", tiles: wmts("mapa-raster", "MTN"), max: 18, by: IGN, contours: true },
  sat: { label: "Satellite", tiles: ["https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}"], max: 18, by: "Imagery © Esri, Maxar, Earthstar Geographics and the GIS User Community" },
  pnoa: { label: "Spain, IGN aerial", tiles: wmts("pnoa-ma", "OI.OrthoimageCoverage"), max: 19, by: IGN },
};
const DEM = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png";
const demBy = () => tr("Terrain") + ': <a href="https://github.com/tilezen/joerd/blob/master/docs/attribution.md" target="_blank" rel="noopener">Mapzen, SRTM</a>';
const TOGGLES = ["contours", "shade", "3d", "trails", "marks"];
let map = null, mapReady = false, here = null, marks = [], failedTiles = 0, demSource = null, scale = null;

function initMap() {
  for (const [k, b] of Object.entries(BASES)) $("base").append(el("option", { value: k }, tr(b.label)));
  $("base").value = prefs.get("base", "topo") in BASES ? prefs.get("base", "topo") : "topo";
  for (const t of TOGGLES) $("t-" + t).checked = prefs.get("t-" + t, t === "marks" ? "1" : "") === "1";
  try {
    map = new maplibregl.Map({
      container: "map", center: [0, 40], zoom: 3, maxPitch: 75, attributionControl: { compact: true }, locale: { "NavigationControl.ZoomIn": tr("Zoom in"), "NavigationControl.ZoomOut": tr("Zoom out"), "NavigationControl.ResetBearing": tr("Drag to turn the map, click to reset north"), "FullscreenControl.Enter": tr("Full screen"), "FullscreenControl.Exit": tr("Leave full screen"), "AttributionControl.ToggleAttribution": tr("Sources of the map") },
      style: { version: 8, sources: {}, layers: [{ id: "ground", type: "background", paint: { "background-color": cssVar("--sunk") } }] },
    });
  } catch {
    map = null; $("map-note").textContent = tr("The map needs WebGL, which this browser has turned off. All statistics work without it."); $("map-note").hidden = false; return;
  }
  map.addControl(new maplibregl.NavigationControl({ visualizePitch: true }), "top-right");
  map.addControl(new maplibregl.FullscreenControl({ container: $("map-box") }), "top-right");
  map.addControl(new FitControl(), "top-right");
  map.addControl(scale = new maplibregl.ScaleControl({ unit: metric() ? "metric" : "imperial" }), "bottom-right");
  map.on("error", e => {
    // Single missing tiles are normal at the edge of a map.
    if (e.sourceId === "base" && ++failedTiles === 8) { $("map-note").textContent = tr("The map images cannot be loaded. Check the internet connection or choose another map."); $("map-note").hidden = false; }
  });
  map.on("data", e => { if (e.sourceId === "base" && e.tile && e.tile.state === "loaded") { failedTiles = 0; $("map-note").hidden = true; } });
  map.on("load", () => {
    demSource = new mlcontour.DemSource({ url: DEM, encoding: "terrarium", maxzoom: 13, worker: true });
    demSource.setupMaplibre(maplibregl);
    map.addSource("track", { type: "geojson", data: { type: "FeatureCollection", features: [] } });
    map.addSource("section", { type: "geojson", data: { type: "FeatureCollection", features: [] } });
    const round = { "line-join": "round", "line-cap": "round" };
    map.addLayer({ id: "track-case", type: "line", source: "track", filter: ["==", ["get", "c"], -1], layout: round, paint: { "line-color": "#10242a", "line-width": ["interpolate", ["linear"], ["zoom"], 9, 4, 15, 8.5] } });
    map.addLayer({ id: "section-line", type: "line", source: "section", layout: round, paint: { "line-color": "#ffe14d", "line-width": ["interpolate", ["linear"], ["zoom"], 9, 9, 15, 17] } }, "track-case");
    map.addLayer({ id: "track-line", type: "line", source: "track", filter: [">=", ["get", "c"], 0], layout: round, paint: { "line-color": ["get", "colour"], "line-width": ["interpolate", ["linear"], ["zoom"], 9, 2.4, 15, 5.5] } });
    mapReady = true; setBase(); setTerrain();
    if (S.cur) drawTrack(true);
  });
  const near = e => {
    if (!S.cur) return;
    const s = S.cur.series, c = Math.cos(e.lngLat.lat * Math.PI / 180); let b = Infinity, bi = 0;
    for (let i = 0; i < s.lat.length; i++) { const d = ((s.lon[i] - e.lngLat.lng) * c) ** 2 + (s.lat[i] - e.lngLat.lat) ** 2; if (d < b) { b = d; bi = i; } }
    const p = map.project([s.lon[bi], s.lat[bi]]);
    return Math.hypot(p.x - e.point.x, p.y - e.point.y) < 25 ? bi : null;
  };
  map.on("mousemove", e => { if (S.play) return; const i = near(e); if (i != null || S.hover != null) setHover(i ?? null); });
  map.on("mouseout", () => !S.play && setHover(null));
}

class FitControl {
  onAdd() { const b = el("button", { type: "button", title: tr("Show the whole track"), "aria-label": tr("Show the whole track"), onclick: () => fit() }); b.innerHTML = '<svg viewBox="0 0 29 29" width="29" height="29" fill="none" stroke="currentColor" stroke-width="2"><path d="M8 12V8h4M17 8h4v4M21 17v4h-4M12 21H8v-4"/></svg>'; b.style.padding = 0; return this.n = el("div", { class: "maplibregl-ctrl maplibregl-ctrl-group" }, b); }
  onRemove() { this.n.remove(); }
}
function fit(i = 0, j = S.cur.series.lat.length - 1) {
  if (!map || !S.cur) return;
  const s = S.cur.series, b = new maplibregl.LngLatBounds();
  for (let k = i; k <= j; k++) b.extend([s.lon[k], s.lat[k]]);
  map.fitBounds(b, { padding: { top: 70, bottom: 60, left: 50, right: 60 }, maxZoom: 16, duration: matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 500, pitch: $("t-3d").checked ? 60 : 0 });
}

function setBase() {
  if (!mapReady) return;
  failedTiles = 0; $("map-note").hidden = true;
  const b = BASES[$("base").value];
  if (map.getLayer("base")) map.removeLayer("base");
  if (map.getSource("base")) map.removeSource("base");
  map.addSource("base", { type: "raster", tiles: b.tiles, tileSize: 256, maxzoom: b.max, attribution: typeof b.by === "function" ? b.by() : b.by });
  map.addLayer({ id: "base", type: "raster", source: "base" }, map.getStyle().layers[1].id);
}

/** Signposted hiking, cycling or mountain bike routes, to suit the activity. */
function setTrails() {
  if (!mapReady) return;
  const kind = !$("t-trails").checked || !S.cur ? null : { cycling: "cycling", mtb: "mtb" }[S.cur.activity] || "hiking";
  if (map.getLayer("trails")) { if (map.getSource("trails").tiles[0].includes(`/${kind}/`)) return; map.removeLayer("trails"); map.removeSource("trails"); }
  if (!kind) return;
  map.addSource("trails", { type: "raster", tiles: [`https://tile.waymarkedtrails.org/${kind}/{z}/{x}/{y}.png`], tileSize: 256, maxzoom: 17, attribution: tr("Routes") + ': <a href="https://waymarkedtrails.org" target="_blank" rel="noopener">Waymarked Trails</a>' });
  map.addLayer({ id: "trails", type: "raster", source: "trails", paint: { "raster-opacity": 0.8 } }, "section-line");
}

function setTerrain() {
  if (!mapReady) return;
  const want = { contours: $("t-contours").checked, shade: $("t-shade").checked, three: $("t-3d").checked };
  if ((want.shade || want.three) && !map.getSource("dem")) {
    map.addSource("dem", { type: "raster-dem", tiles: [DEM], encoding: "terrarium", tileSize: 256, maxzoom: 14, attribution: demBy() });
    // Terrain and shading need separate sources to look right together.
    map.addSource("dem-shade", { type: "raster-dem", tiles: [DEM], encoding: "terrarium", tileSize: 256, maxzoom: 14 });
  }
  if (want.shade && !map.getLayer("shade")) map.addLayer({ id: "shade", type: "hillshade", source: "dem-shade", paint: { "hillshade-exaggeration": 0.45, "hillshade-shadow-color": "#3a2c1c" } }, "section-line");
  if (!want.shade && map.getLayer("shade")) map.removeLayer("shade");
  for (const l of ["contour-text", "contour"]) if (map.getLayer(l)) map.removeLayer(l);
  if (map.getSource("contours")) map.removeSource("contours");
  if (want.contours) {
    const ft = !metric();
    map.addSource("contours", {
      type: "vector", maxzoom: 15, attribution: demBy(),
      tiles: [demSource.contourProtocolUrl({
        multiplier: ft ? 3.28084 : 1, overzoom: 1, elevationKey: "ele", levelKey: "level", contourLayer: "contours",
        thresholds: ft ? { 9: [500, 2500], 11: [200, 1000], 12: [100, 500], 14: [40, 200] } : { 9: [200, 1000], 11: [100, 500], 12: [50, 200], 13: [20, 100], 15: [10, 50] },
      })],
    });
    map.addLayer({ id: "contour", type: "line", source: "contours", "source-layer": "contours", paint: { "line-color": "#8a4b14", "line-opacity": 0.75, "line-width": ["match", ["get", "level"], 1, 1.3, 0.6] } }, "section-line");
    map.addLayer({
      id: "contour-text", type: "symbol", source: "contours", "source-layer": "contours", filter: [">", ["get", "level"], 0],
      layout: { "symbol-placement": "line", "text-field": ["concat", ["to-string", ["get", "ele"]], ft ? " ft" : " m"], "text-size": 11, "text-font": ["sans-serif"] },
      paint: { "text-color": "#6d3809", "text-halo-color": "#fff", "text-halo-width": 1.3 },
    }, "section-line");
  }
  map.setTerrain(want.three ? { source: "dem", exaggeration: 1.3 } : null);
}

function drawTrack(refit) {
  const c = colouring(), box = $("legend");
  box.hidden = !c.legend; box.className = c.words ? "words" : "";
  if (c.legend) box.replaceChildren(...c.legend.map(([col, t]) => el("div", {}, el("i", { style: `background:${col}` }), t)));
  if (!mapReady) return;
  const s = S.cur.series, pt = i => [s.lon[i], s.lat[i]], n = s.lat.length, feats = [];
  const line = (a, b, k, colour) => { const co = []; for (let i = a; i <= b; i++) co.push(pt(i)); return { type: "Feature", properties: { c: k, colour }, geometry: { type: "LineString", coordinates: co } }; };
  feats.push(line(0, n - 1, -1, ""));
  for (let a = 0; a < n - 1;) { let b = a + 1; while (b < n - 1 && c.cls[b] === c.cls[a]) b++; feats.push(line(a, b, c.cls[a], c.pal[c.cls[a]])); a = b; }
  map.getSource("track").setData({ type: "FeatureCollection", features: feats });
  drawSection(); drawMarks(); setTrails();
  if (refit) fit();
}
function drawSection() {
  if (!mapReady || !S.cur) return;
  const s = S.cur.series, f = [];
  if (S.sel) { const co = []; for (let i = S.sel[0]; i <= S.sel[1]; i++) co.push([s.lon[i], s.lat[i]]); f.push({ type: "Feature", properties: {}, geometry: { type: "LineString", coordinates: co } }); }
  map.getSource("section").setData({ type: "FeatureCollection", features: f });
}

function drawMarks() {
  marks.forEach(m => m.remove()); marks = [];
  if (!mapReady || !S.cur) return;
  const a = S.cur, s = a.series, last = s.x.length - 1;
  const put = (lon, lat, cls, text, title, z = 0) => {
    const n = el("div", { class: "mark " + cls, title }, text); n.style.zIndex = z;
    marks.push(new maplibregl.Marker({ element: n }).setLngLat([lon, lat]).addTo(map));
  };
  const both = a.summary.start_end < 60;
  if ($("t-marks").checked) {
    const u = metric() ? 1000 : 1609.344, total = a.summary.distance / u, step = [1, 2, 5, 10, 20, 50, 100].find(k => total / k <= 22) || 200;
    for (let k = step; k < total - step * 0.3; k += step) { const i = indexAt(k * u); put(s.lon[i], s.lat[i], "", String(k), F.dist(k * u, 0)); }
    for (const x of a.stops) if (x.duration >= 120) put(x.lon, x.lat, "stop", F.hm(x.duration), tr`Stop at ${F.clock(x.start, a.utc_offset)}`);
    for (const w of a.waypoints.slice(0, 200)) put(w.lon, w.lat, "way", w.name.slice(0, 28), w.name);
  }
  if (!both) put(s.lon[last], s.lat[last], "end", tr("Finish"), tr("Finish"), 1);
  put(s.lon[0], s.lat[0], "end", tr(both ? "Start and finish" : "Start"), tr("Start"), 2);
}

/* ---------- section and hover ---------- */
function indexAt(x, key = "x") {
  const v = S.cur.series[key]; let a = 0, b = v.length - 1;
  while (b - a > 1) { const m = (a + b) >> 1; if (v[m] <= x) a = m; else b = m; }
  return x - v[a] < v[b] - x ? a : b;
}
function selectRange(from, to) { setSel([indexAt(from), indexAt(to)]); fit(...S.sel); }
function setSel(sel) { S.sel = sel && sel[1] > sel[0] ? sel : null; drawSection(); drawChart(); renderSection(); }

function renderSection() {
  const box = $("section");
  if (!S.sel) return box.replaceChildren(tr("Drag across the profile to see the numbers for a section."));
  const s = S.cur.series, [i, j] = S.sel, d = s.x[j] - s.x[i], out = [];
  const add = (k, v) => out.push(el("span", {}, tr(k) + " ", el("b", {}, v)));
  add("Section", tr`${F.dist(s.x[i], 1)} to ${F.dist(s.x[j], 1)}`); add("Length", F.dist(d));
  if (s.mt.length) { const m = s.mt[j] - s.mt[i]; add("Moving", F.dur(m)); if (m > 0) add(onFoot(S.cur.activity) ? "Pace" : "Speed", onFoot(S.cur.activity) ? F.pace(d / m) : F.speed(d / m)); }
  if (s.ele.length) {
    let up = 0, down = 0; for (let k = i; k < j; k++) { const h = s.ele[k + 1] - s.ele[k]; if (h > 0) up += h; else down -= h; }
    add("Up", F.ele(up)); add("Down", F.ele(down)); add("Average gradient", F.pct((s.ele[j] - s.ele[i]) / (d || 1), 1));
  }
  if (s.hr.length) add("Heart rate", `${Math.round(s.hr.slice(i, j + 1).reduce((a, b) => a + b, 0) / (j - i + 1))} ${tr("bpm")}`);
  out.push(el("button", { onclick: () => { setSel(null); fit(); } }, tr("Clear")));
  box.replaceChildren(...out);
}

let hoverFrame = 0;
function setHover(i) {
  if (i === S.hover) return;
  S.hover = i;
  if (map && mapReady) {
    if (i == null) { here?.remove(); here = null; }
    else {
      const p = [S.cur.series.lon[i], S.cur.series.lat[i]];
      if (!here) here = new maplibregl.Marker({ element: el("div", { class: "here", style: "z-index:5" }) }).setLngLat(p).addTo(map); else here.setLngLat(p);
    }
  }
  if (!hoverFrame) hoverFrame = requestAnimationFrame(() => { hoverFrame = 0; drawOverlay(); readout(); });
}
function readout() {
  const o = $("readout"), i = S.hover;
  if (i == null || !S.cur) return o.replaceChildren(tr("Point at the track or the profile to see the details of a place."));
  const s = S.cur.series, bits = [F.dist(s.x[i])];
  if (s.ele.length) bits.push(F.ele(s.ele[i]));
  if (s.grade.length) bits.push(F.pct(s.grade[i]));
  if (s.speed.length) bits.push(F.speed(s.speed[i]));
  for (const k of ["hr", "cad", "power"]) if (s[k].length) bits.push(METRICS[k].f(s[k][i]));
  if (s.surface.length) bits.push(tr(SURFACES[s.surface[i]]));
  if (s.t.length) bits.push(F.clock(s.t[i], S.cur.utc_offset));
  o.replaceChildren(...bits.map(b => el("b", {}, b)));
}

/* ---------- chart ---------- */
let base = null, geo = null; // cached picture and geometry of the chart
function niceTicks(lo, hi, n) {
  const raw = (hi - lo) / n || 1, p = 10 ** Math.floor(Math.log10(raw)), st = [1, 2, 5, 10].map(k => k * p).find(k => k >= raw * 0.99), out = [];
  for (let v = Math.ceil(lo / st - 1e-9) * st; v <= hi + st * 1e-6; v += st) out.push(Math.round(v / st) * st);
  return out;
}
function drawChart() {
  const cv = $("chart"); if (!S.cur || !cv.clientWidth) return;
  const s = S.cur.series, dpr = window.devicePixelRatio || 1, W = cv.clientWidth, H = cv.clientHeight, n = s.x.length;
  cv.width = W * dpr; cv.height = H * dpr;
  base = document.createElement("canvas"); base.width = cv.width; base.height = cv.height;
  const g = base.getContext("2d"); g.scale(dpr, dpr);
  g.font = "12px Overpass, sans-serif"; g.textBaseline = "middle";
  const X = s[S.axis], x0 = X[0], x1 = X[n - 1], L = 54, R = 10, B = 20;
  const second = $("second").value && s[$("second").value].length ? $("second").value : null, hasEle = s.ele.length > 0;
  const plotH = H - B - 12;
  const top1 = 12, h1 = hasEle ? (second ? plotH * 0.62 : plotH) : 0, top2 = hasEle ? top1 + h1 + 16 : top1, h2 = second ? H - B - top2 : 0;
  const px = v => L + (v - x0) / (x1 - x0 || 1) * (W - L - R);
  geo = { L, R, x0, x1, W, H, top1, h1, top2, h2, px, second, hasEle };
  const ink = cssVar("--soft"), grid = cssVar("--grid"), c = colouring();

  // x axis
  g.fillStyle = ink; g.strokeStyle = grid; g.lineWidth = 1; g.textAlign = "center";
  const fmt = [];
  if (S.axis === "x") { const u = metric() ? 1000 : 1609.344; for (const t of niceTicks(0, x1 / u, Math.min(12, W / 70))) fmt.push([t * u, `${num(+t.toFixed(2))}${t === 0 ? (metric() ? " km" : " mi") : ""}`]); }
  else { const st = [300, 600, 900, 1800, 3600, 7200, 14400, 28800, 86400].find(k => (x1 - x0) / k <= W / 75) || 172800, o = S.axis === "t" ? S.cur.utc_offset : 0; for (let t = Math.ceil((x0 + o) / st) * st - o; t <= x1; t += st) fmt.push([t, S.axis === "t" ? F.clock(t, o) : F.hm(t)]); }
  for (const [v, l] of fmt) { const x = px(v); g.beginPath(); g.moveTo(x, top1); g.lineTo(x, H - B); g.stroke(); g.fillText(l, clamp(x, L + 4, W - 20), H - 8); }

  const panel = (vals, k, top, h, unit, zero) => {
    let lo = Infinity, hi = -Infinity; for (const v of vals) { if (v < lo) lo = v; if (v > hi) hi = v; }
    lo *= k; hi *= k; if (zero) lo = Math.min(0, lo); const pad = Math.max((hi - lo) * 0.06, 1); hi += pad; if (!zero) lo -= pad;
    const y = v => top + h - (v * k - lo) / (hi - lo) * h;
    g.textAlign = "right"; g.fillStyle = ink; g.strokeStyle = grid;
    niceTicks(lo, hi, Math.max(3, h / 34)).forEach((t, i, all) => { const yy = top + h - (t - lo) / (hi - lo) * h; g.beginPath(); g.moveTo(L, yy); g.lineTo(W - R, yy); g.stroke(); g.fillText(`${num(+t.toFixed(1))}${i === all.length - 1 ? " " + unit : ""}`, L - 5, yy + 1); });
    return y;
  };
  if (hasEle) {
    const y = panel(s.ele, metric() ? 1 : 3.28084, top1, h1, metric() ? "m" : "ft", false), bot = top1 + h1;
    geo.y1 = i => y(s.ele[i]);
    for (let a = 0; a < n - 1;) {
      let b = a + 1; while (b < n - 1 && c.cls[b] === c.cls[a]) b++;
      g.beginPath(); g.moveTo(px(X[a]), bot);
      for (let i = a; i <= b; i++) g.lineTo(px(X[i]), y(s.ele[i]));
      // Half a pixel of overlap hides the seam between two colours.
      g.lineTo(px(X[b]) + 0.5, bot); g.closePath(); g.fillStyle = c.legend ? c.pal[c.cls[a]] : cssVar("--area"); g.fill(); a = b;
    }
    g.beginPath(); for (let i = 0; i < n; i++) g.lineTo(px(X[i]), y(s.ele[i])); g.strokeStyle = cssVar("--ink"); g.lineWidth = 1.5; g.lineJoin = "round"; g.stroke();
  }
  if (second) {
    const m = METRICS[second], y = panel(s[second], m.k(), top2, h2, m.unit(), second === "speed" || second === "power" || second === "cad");
    geo.y2 = i => y(s[second][i]);
    g.save(); g.beginPath(); g.rect(L, top2 - 2, W - L - R, h2 + 4); g.clip();
    g.beginPath(); for (let i = 0; i < n; i++) g.lineTo(px(X[i]), y(s[second][i])); g.strokeStyle = cssVar("--s1"); g.lineWidth = 1.5; g.stroke(); g.restore();
    g.fillStyle = ink; g.textAlign = "left"; g.fillText(tr(m.label), L + 2, top2 - 7);
  }
  drawOverlay();
}
function drawOverlay() {
  const cv = $("chart"); if (!base || !S.cur) return;
  const g = cv.getContext("2d"), dpr = window.devicePixelRatio || 1, { px, H, L, W, R } = geo, X = S.cur.series[S.axis];
  g.setTransform(1, 0, 0, 1, 0, 0); g.clearRect(0, 0, cv.width, cv.height); g.drawImage(base, 0, 0); g.scale(dpr, dpr);
  if (S.sel) {
    const a = px(X[S.sel[0]]), b = px(X[S.sel[1]]);
    g.fillStyle = cssVar("--panel"); g.globalAlpha = 0.68; g.fillRect(L, 4, a - L, H - 24); g.fillRect(b, 4, W - R - b, H - 24); g.globalAlpha = 1;
    g.strokeStyle = cssVar("--ink"); g.lineWidth = 1; g.strokeRect(a, 4.5, b - a, H - 25);
  }
  if (S.hover != null) {
    const x = px(X[S.hover]); g.strokeStyle = cssVar("--trail"); g.lineWidth = 1.5; g.beginPath(); g.moveTo(x, 4); g.lineTo(x, H - 20); g.stroke();
    for (const y of [geo.hasEle && geo.y1, geo.second && geo.y2]) if (y) { g.beginPath(); g.arc(x, y(S.hover), 4.5, 0, 7); g.fillStyle = cssVar("--trail"); g.fill(); g.strokeStyle = cssVar("--panel"); g.lineWidth = 2; g.stroke(); }
  }
}
function chartEvents() {
  const cv = $("chart"); let from = null;
  const idx = e => { const r = cv.getBoundingClientRect(), f = clamp((e.clientX - r.left - geo.L) / (r.width - geo.L - geo.R), 0, 1); return indexAt(geo.x0 + f * (geo.x1 - geo.x0), S.axis); };
  cv.addEventListener("pointerdown", e => { if (!S.cur || e.button) return; from = { i: idx(e), x: e.clientX }; cv.setPointerCapture(e.pointerId); });
  cv.addEventListener("pointermove", e => {
    if (!S.cur || !geo) return; const i = idx(e); if (!S.play) setHover(i);
    if (from && Math.abs(e.clientX - from.x) > 4) setSel([Math.min(from.i, i), Math.max(from.i, i)]);
  });
  cv.addEventListener("pointerup", e => { if (!from) return; const click = Math.abs(e.clientX - from.x) <= 4; from = null; if (click) { if (S.sel) setSel(null); else if (map) map.easeTo({ center: [S.cur.series.lon[idx(e)], S.cur.series.lat[idx(e)]] }); } else if (S.sel) fit(...S.sel); });
  cv.addEventListener("pointerleave", () => !S.play && setHover(null));
  cv.addEventListener("keydown", e => {
    if (!S.cur || (e.key !== "ArrowLeft" && e.key !== "ArrowRight")) return;
    e.preventDefault(); const n = S.cur.series.x.length, st = e.shiftKey ? Math.ceil(n / 50) : Math.ceil(n / 500);
    setHover(clamp((S.hover ?? 0) + (e.key === "ArrowRight" ? st : -st), 0, n - 1));
  });
  new ResizeObserver(() => drawChart()).observe(cv);
}

/* ---------- replay ---------- */
function stopReplay() { if (S.play) { cancelAnimationFrame(S.play.f); S.play = null; } $("play").textContent = tr("Replay"); }
function replay() {
  if (S.play) return stopReplay();
  const s = S.cur?.series; if (!s || !s.mt.length) return;
  const [a, b] = S.sel || [0, s.mt.length - 1], p = { m: s.mt[S.hover != null && S.hover > a && S.hover < b ? S.hover : a], last: performance.now(), i: a };
  S.play = p; $("play").textContent = tr("Pause");
  const tick = now => {
    if (S.play !== p) return;
    p.m += Math.min(now - p.last, 200) / 1000 * +$("play-speed").value; p.last = now;
    if (p.m >= s.mt[b]) { setHover(b); return stopReplay(); }
    const i = indexAt(p.m, "mt"); setHover(i);
    if (map) { const q = map.project([s.lon[i], s.lat[i]]), c = map.getContainer(); if (q.x < 60 || q.y < 60 || q.x > c.clientWidth - 60 || q.y > c.clientHeight - 60) map.easeTo({ center: [s.lon[i], s.lat[i]], duration: 400 }); }
    p.f = requestAnimationFrame(tick);
  };
  p.f = requestAnimationFrame(tick);
}

/* ---------- settings and theme ---------- */
function applyTheme() {
  const t = prefs.get("theme", ""), dark = t ? t === "dark" : matchMedia("(prefers-color-scheme: dark)").matches;
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}
// Settings are stored in kg and m; the form shows the units chosen in it.
const LIMITS = { weight: [20, 300], bike_weight: [0, 60], pack_weight: [0, 60], ele_threshold: [0, 50] };
const toShown = (k, us) => !us ? 1 : k === "ele_threshold" ? 3.28084 : 1 / 0.45359237;
const formValues = {}; // what the form stands for, in kg and m
function showFormUnits() {
  const f = $("settings").querySelector("form"), us = f.elements.units.value === "imperial";
  for (const [k, [lo, hi]] of Object.entries(LIMITS)) {
    const i = f.elements[k], c = toShown(k, us), v = formValues[k];
    i.min = Math.floor(lo * c); i.max = Math.floor(hi * c); i.value = v == null ? "" : +(v * c).toFixed(1);
    i.oninput = () => (formValues[k] = i.value === "" ? null : +i.value / c);
  }
  for (const n of f.querySelectorAll("[data-unit]")) n.textContent = n.dataset.unit === "weight" ? (us ? "lb" : "kg") : (us ? "ft" : "m");
}
function openSettings() {
  const f = $("settings").querySelector("form").elements, o = S.options;
  f.units.value = S.units; f.theme.value = prefs.get("theme", ""); f.lang.value = L.choice ?? ""; f.max_hr.value = o.max_hr ?? ""; f.smoothing.value = o.smoothing;
  for (const k in LIMITS) formValues[k] = o[k];
  showFormUnits(); f.units.onchange = showFormUnits;
  $("settings").showModal();
}
const saveSettings = guard(async () => {
  const f = $("settings").querySelector("form").elements;
  prefs.set("theme", f.theme.value); applyTheme();
  const before = L.code, o = await api("settings", { units: f.units.value, lang: f.lang.value || null, options: { ...formValues, max_hr: f.max_hr.value === "" ? null : +f.max_hr.value, smoothing: f.smoothing.value } });
  if (o.lang !== before) { prefs.set("open", S.id ?? ""); return location.reload(); }
  applyOverview(o);
  scale?.setUnit(metric() ? "metric" : "imperial");
  renderLibrary(); setTerrain();
  if (S.id != null) await openTrack(S.id, true);
});

/* ---------- start ---------- */
async function start() {
  applyTheme();
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => { applyTheme(); drawChart(); });
  if (STATIC) {
    L.code = STATIC.lang; L.strings = STATIC.strings;
    S.units = STATIC.units;
    S.tracks = STATIC.tracks.map((a, id) => ({ id, file: a.file, name: a.name, activity: a.activity, start: a.start, utc_offset: a.utc_offset, summary: a.summary }));
    $("add").hidden = $("open-settings").hidden = true;
    if (S.tracks.length === 1) $("app").classList.add("single");
  } else {
    // The program ends when no window holds this connection any more.
    window.alive = new EventSource("/api/window");
    const o = await api("tracks");
    L.code = o.lang; L.strings = o.strings;
    const bad = o.skipped.map(trError);
    applyOverview(o);
    if (bad.length) toastBad(bad);
  }
  translatePage();
  initMap(); chartEvents(); renderLibrary();
  $("filter-activity").onchange = $("sort").onchange = renderLibrary;
  $("base").onchange = () => { prefs.set("base", $("base").value); setBase(); };
  $("colour").onchange = e => { S.colour = e.target.value; prefs.set("colour", S.colour); drawTrack(); drawChart(); };
  $("second").onchange = e => { S.second = e.target.value; prefs.set("second", S.second); drawChart(); };
  $("axis").onchange = e => { S.axis = e.target.value; drawChart(); };
  for (const t of TOGGLES) $("t-" + t).onchange = e => {
    prefs.set("t-" + t, e.target.checked ? "1" : ""); if (t === "marks") return drawMarks();
    if (t === "trails") return setTrails();
    setTerrain();
    // The view shifts once the heights have arrived, so fit again then.
    if (t === "3d" && map) { map.setBearing(0); fit(...(S.sel || [])); if (e.target.checked) map.once("idle", () => $("t-3d").checked && fit(...(S.sel || []))); }
  };
  $("play").onclick = replay;
  $("open-settings").onclick = openSettings;
  $("settings").addEventListener("close", () => { if ($("settings").returnValue === "save") saveSettings(); $("settings").returnValue = ""; });
  $("add-files").onclick = $("empty-add").onclick = () => $("pick-files").click();
  $("add-folder").onclick = () => $("pick-folder").click();
  for (const p of ["pick-files", "pick-folder"]) $(p).onchange = guard(async e => { const f = [...e.target.files]; e.target.value = ""; if (f.length) await addFiles(f); });
  if (!STATIC) {
    let depth = 0;
    addEventListener("dragenter", e => { if (e.dataTransfer?.types.includes("Files")) { depth++; $("drop").hidden = false; } });
    addEventListener("dragleave", () => { if (--depth <= 0) { depth = 0; $("drop").hidden = true; } });
    addEventListener("dragover", e => e.preventDefault());
    addEventListener("drop", guard(async e => { e.preventDefault(); depth = 0; $("drop").hidden = true; await addFiles(e.dataTransfer.files); }));
  }
  addEventListener("keydown", e => {
    if (e.target.closest("input, select, button, dialog, summary") || e.ctrlKey || e.metaKey) return;
    if (e.key === " ") { e.preventDefault(); replay(); }
    if (e.key === "Escape" && S.sel) { setSel(null); fit(); }
  });
  // Changing the language reloads the page; stay on the same track.
  const last = prefs.get("open", ""); prefs.set("open", "");
  if (S.tracks.length) await openTrack((S.tracks.find(t => String(t.id) === last) ?? S.tracks[0]).id);
  document.fonts?.ready.then(drawChart);
}
guard(start)().finally(() => document.body.classList.remove("starting"));
