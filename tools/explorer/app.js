import init, {
  parse_eocd,
  parse_central_dir,
  parse_local_data_offset,
  parse_package_header_size,
  parse_package,
} from '../../pkg/ib_web.js';

const EOCD_TAIL_MAX = 65557;
const LFH_SIZE = 30;
const PKG_PREFIX_SIZE = 12;
const PAGE_SIZE = 500;

const $ = (id) => document.getElementById(id);
const apkInput = $('apk-input');
const statusEl = $('status');
const errorEl = $('error');
const pkgFilter = $('pkg-filter');
const tabXxx = $('tab-xxx');
const tabMp3 = $('tab-mp3');
const pkgListEl = $('pkg-list');
const pkgMetaEl = $('pkg-meta');
const classChipsEl = $('class-chips');
const objFilter = $('obj-filter');
const tabExports = $('tab-exports');
const tabImports = $('tab-imports');
const objTableEl = $('obj-table');
const tableWrap = objTableEl.parentElement;
const showMoreBtn = $('show-more');

let wasmReady = null;
let apkToken = 0;
let pkgToken = 0;
let loadingApk = false;
let currentFile = null;
let entries = { xxx: [], mp3: [] };
let sidebarTab = 'xxx';
let selectedEntry = null;
let currentPkg = null;
let classCounts = [];
let selectedClass = null;
let objTab = 'exports';
let rowLimit = PAGE_SIZE;

const errMsg = (e) => e?.message || String(e);
const setError = (msg) => { errorEl.textContent = msg; };

async function sliceBytes(file, start, len, label = 'Read') {
  if (
    !Number.isFinite(start) ||
    !Number.isFinite(len) ||
    start < 0 ||
    len < 0 ||
    start + len > file.size
  ) {
    throw new Error(`${label} out of bounds (${start} + ${len} > ${file.size})`);
  }
  return new Uint8Array(await file.slice(start, start + len).arrayBuffer());
}

function fmtBytes(n) {
  if (n < 1024) return `${n} B`;
  const units = ['KiB', 'MiB', 'GiB'];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v >= 100 ? 0 : 1)} ${units[i]}`;
}

function fmtHex(n, pad = 0) {
  if (n < 0) return String(n);
  return `0x${n.toString(16).toUpperCase().padStart(pad, '0')}`;
}

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function syncTabs(a, b, firstActive) {
  for (const [btn, on] of [[a, firstActive], [b, !firstActive]]) {
    btn.classList.toggle('active', on);
    btn.setAttribute('aria-selected', String(on));
  }
}

function setMetaMessage(text) {
  pkgMetaEl.replaceChildren(el('div', 'empty', text));
}

function renderSidebarTabs() {
  tabXxx.textContent = currentFile ? `.xxx (${entries.xxx.length})` : '.xxx';
  tabMp3.textContent = currentFile ? `.mp3 (${entries.mp3.length})` : '.mp3';
  syncTabs(tabXxx, tabMp3, sidebarTab === 'xxx');
}

function renderPkgList() {
  if (!currentFile) {
    const msg = loadingApk
      ? 'Reading APK directory…'
      : 'Open a local .apk file to browse packages.';
    pkgListEl.replaceChildren(el('div', 'empty', msg));
    return;
  }
  const q = pkgFilter.value.trim().toLowerCase();
  const list = entries[sidebarTab];
  const isXxx = sidebarTab === 'xxx';
  const frag = document.createDocumentFragment();
  let count = 0;

  for (const entry of list) {
    if (q && !entry.name.toLowerCase().includes(q)) continue;
    const item = el(isXxx ? 'button' : 'div', 'pkg-item');
    item.title = entry.name;
    if (isXxx) {
      item.type = 'button';
      if (entry === selectedEntry) item.classList.add('active');
      item.addEventListener('click', () => loadPackage(entry, item));
    }
    item.append(
      el('span', 'pkg-name', entry.base),
      el('span', 'pkg-size', fmtBytes(entry.uncompressed_size)),
    );
    frag.append(item);
    count++;
  }

  if (count === 0) {
    pkgListEl.replaceChildren(el('div', 'empty', `No matching .${sidebarTab} files.`));
    return;
  }
  pkgListEl.replaceChildren(frag);
}

function renderPkgMeta() {
  if (!currentPkg || !selectedEntry) return;
  const pairs = [
    ['Folder', currentPkg.folder || '(empty)'],
    ['Flags', fmtHex(currentPkg.package_flags, 8)],
    ['Engine', String(currentPkg.engine_version)],
    ['Cooker', String(currentPkg.cooker_version)],
    ['Header', `${fmtBytes(currentPkg.total_header_size)} / ${fmtBytes(selectedEntry.uncompressed_size)}`],
    ['Names', currentPkg.name_count.toLocaleString()],
    ['Exports', currentPkg.exports.length.toLocaleString()],
    ['Imports', currentPkg.imports.length.toLocaleString()],
  ];
  const dl = el('dl', 'meta-grid');
  for (const [k, v] of pairs) {
    const pair = el('div', 'meta-pair');
    pair.append(el('dt', '', k), el('dd', '', v));
    dl.append(pair);
  }
  pkgMetaEl.replaceChildren(
    el('div', 'meta-title', selectedEntry.base),
    el('div', 'meta-path', selectedEntry.name),
    dl,
  );
}

function renderObjTabs() {
  tabExports.textContent = currentPkg ? `Exports (${currentPkg.exports.length.toLocaleString()})` : 'Exports';
  tabImports.textContent = currentPkg ? `Imports (${currentPkg.imports.length.toLocaleString()})` : 'Imports';
  syncTabs(tabExports, tabImports, objTab === 'exports');
}

function renderClassChips() {
  if (!currentPkg || objTab !== 'exports') {
    classChipsEl.replaceChildren();
    return;
  }
  const frag = document.createDocumentFragment();
  const makeChip = (label, cls) => {
    const btn = el('button', selectedClass === cls ? 'active' : '', label);
    btn.type = 'button';
    btn.addEventListener('click', () => {
      selectedClass = cls;
      rowLimit = PAGE_SIZE;
      classChipsEl.querySelector('.active')?.classList.remove('active');
      btn.classList.add('active');
      renderObjTable();
    });
    frag.append(btn);
  };

  makeChip(`All (${currentPkg.exports.length.toLocaleString()})`, null);
  for (const [cls, count] of classCounts) {
    makeChip(`${cls} (${count.toLocaleString()})`, cls);
  }
  classChipsEl.replaceChildren(frag);
}

function renderObjTable() {
  if (!currentPkg) {
    objTableEl.replaceChildren();
    showMoreBtn.hidden = true;
    return;
  }

  const isExports = objTab === 'exports';
  const q = objFilter.value.trim().toLowerCase();
  const tbody = document.createElement('tbody');
  const frag = document.createDocumentFragment();
  const cols = isExports
    ? [['Class'], ['Path'], ['Size (B)', true], ['Offset', true]]
    : [['Class'], ['Outer'], ['Name']];
  let total = 0;
  let shown = 0;

  const appendRow = (...cells) => {
    const tr = document.createElement('tr');
    tr.append(...cells);
    frag.append(tr);
    shown++;
  };

  if (isExports) {
    for (const exp of currentPkg.exports) {
      if (selectedClass !== null && exp.class !== selectedClass) continue;
      if (q && !exp.class.toLowerCase().includes(q) && !exp.path.toLowerCase().includes(q)) continue;
      if (total++ < rowLimit) {
        const sizeTd = el('td', 'num', exp.size.toLocaleString());
        if (exp.size >= 1024) sizeTd.title = fmtBytes(exp.size);
        appendRow(el('td', '', exp.class), el('td', '', exp.path), sizeTd, el('td', 'num', fmtHex(exp.offset)));
      }
    }
  } else {
    for (const imp of currentPkg.imports) {
      const fullClass = `${imp.class_package}.${imp.class_name}`;
      if (
        q &&
        !fullClass.toLowerCase().includes(q) &&
        !imp.outer.toLowerCase().includes(q) &&
        !imp.name.toLowerCase().includes(q)
      ) {
        continue;
      }
      if (total++ < rowLimit) {
        appendRow(el('td', '', fullClass), el('td', '', imp.outer), el('td', '', imp.name));
      }
    }
  }

  if (total === 0) {
    const tr = document.createElement('tr');
    const td = el('td', 'empty', `No matching ${objTab}.`);
    td.colSpan = cols.length;
    tr.append(td);
    frag.append(tr);
  }

  const thead = document.createElement('thead');
  const headTr = document.createElement('tr');
  for (const [label, isNum] of cols) headTr.append(el('th', isNum ? 'num' : '', label));
  thead.append(headTr);
  tbody.append(frag);
  objTableEl.replaceChildren(thead, tbody);

  showMoreBtn.hidden = total <= shown;
  if (total > shown) {
    showMoreBtn.textContent = `Show more (${shown.toLocaleString()} of ${total.toLocaleString()})`;
  }
}

function clearDetail(msg, entry = null) {
  selectedEntry = entry;
  currentPkg = null;
  classCounts = [];
  selectedClass = null;
  rowLimit = PAGE_SIZE;
  if (tableWrap) tableWrap.scrollTop = 0;
  setMetaMessage(msg);
  classChipsEl.replaceChildren();
  renderObjTabs();
  renderObjTable();
}

async function loadApk(file) {
  const token = ++apkToken;
  ++pkgToken;
  setError('');
  loadingApk = true;
  currentFile = null;
  entries = { xxx: [], mp3: [] };
  statusEl.textContent = `Loading ${file.name}…`;
  renderSidebarTabs();
  renderPkgList();
  clearDetail('Select a .xxx package to inspect its header, exports, and imports.');

  try {
    wasmReady ??= init().catch((e) => {
      wasmReady = null;
      throw e;
    });
    await wasmReady;
    if (token !== apkToken) return;

    const tailLen = Math.min(file.size, EOCD_TAIL_MAX);
    const tail = await sliceBytes(file, file.size - tailLen, tailLen, 'EOCD tail');
    if (token !== apkToken) return;

    const eocd = JSON.parse(parse_eocd(tail));
    const cd = await sliceBytes(file, eocd.cd_offset, eocd.cd_size, 'Central Directory');
    if (token !== apkToken) return;

    const all = JSON.parse(parse_central_dir(cd, eocd.entry_count));
    const xxx = [];
    const mp3 = [];
    for (const raw of all) {
      const lower = raw.name.toLowerCase();
      const bucket = lower.endsWith('.xxx') ? xxx : lower.endsWith('.mp3') ? mp3 : null;
      if (bucket) bucket.push({ ...raw, base: raw.name.slice(raw.name.lastIndexOf('/') + 1) });
    }
    const byName = (a, b) =>
      a.base.localeCompare(b.base, undefined, { sensitivity: 'base' }) ||
      a.name.localeCompare(b.name);
    xxx.sort(byName);
    mp3.sort(byName);

    loadingApk = false;
    currentFile = file;
    entries = { xxx, mp3 };
    statusEl.textContent = `${file.name} (${fmtBytes(file.size)}) — ${xxx.length} .xxx, ${mp3.length} .mp3`;
    renderSidebarTabs();
    renderPkgList();
  } catch (e) {
    if (token !== apkToken) return;
    loadingApk = false;
    setError(errMsg(e));
    statusEl.textContent = 'Failed to load APK';
    renderPkgList();
  }
}

async function loadPackage(entry, clickedBtn) {
  const file = currentFile;
  if (!file) return;
  const myApk = apkToken;
  const token = ++pkgToken;
  setError('');

  pkgListEl.querySelector('.active')?.classList.remove('active');
  clickedBtn?.classList.add('active');
  clearDetail(`Loading ${entry.base}…`, entry);

  try {
    if (entry.method !== 0) {
      throw new Error(`Unsupported compression method ${entry.method} (only STORE / 0 is supported)`);
    }
    if (entry.compressed_size !== entry.uncompressed_size) {
      throw new Error(`STORE size mismatch (compressed ${entry.compressed_size} != uncompressed ${entry.uncompressed_size})`);
    }
    if (entry.uncompressed_size < PKG_PREFIX_SIZE) {
      throw new Error(`Package entry is smaller than ${PKG_PREFIX_SIZE} bytes (${entry.uncompressed_size})`);
    }

    const lfh = await sliceBytes(file, entry.local_header_offset, LFH_SIZE, 'Local File Header');
    if (token !== pkgToken || myApk !== apkToken) return;

    const dataOffset = parse_local_data_offset(lfh, entry.local_header_offset);
    const prefix = await sliceBytes(file, dataOffset, PKG_PREFIX_SIZE, 'Package prefix');
    if (token !== pkgToken || myApk !== apkToken) return;

    const headerSize = parse_package_header_size(prefix);
    if (headerSize < PKG_PREFIX_SIZE || headerSize > entry.uncompressed_size) {
      throw new Error(`Invalid package header size (${headerSize} B for ${entry.uncompressed_size} B entry)`);
    }

    const header = await sliceBytes(file, dataOffset, headerSize, 'Package header');
    if (token !== pkgToken || myApk !== apkToken) return;

    const pkg = JSON.parse(parse_package(header));
    const counts = new Map();
    for (const exp of pkg.exports) {
      counts.set(exp.class, (counts.get(exp.class) || 0) + 1);
    }
    classCounts = [...counts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
    currentPkg = pkg;

    renderPkgMeta();
    renderObjTabs();
    renderClassChips();
    if (tableWrap) tableWrap.scrollTop = 0;
    renderObjTable();
  } catch (e) {
    if (token !== pkgToken || myApk !== apkToken) return;
    setError(`${entry.base}: ${errMsg(e)}`);
    setMetaMessage('Failed to inspect package.');
  }
}

apkInput.addEventListener('change', () => {
  const file = apkInput.files?.[0];
  apkInput.value = '';
  if (file) loadApk(file);
});

pkgFilter.addEventListener('input', renderPkgList);

for (const [btn, tab] of [[tabXxx, 'xxx'], [tabMp3, 'mp3']]) {
  btn.addEventListener('click', () => {
    if (sidebarTab === tab) return;
    sidebarTab = tab;
    renderSidebarTabs();
    renderPkgList();
  });
}

objFilter.addEventListener('input', () => {
  rowLimit = PAGE_SIZE;
  renderObjTable();
});

for (const [btn, tab] of [[tabExports, 'exports'], [tabImports, 'imports']]) {
  btn.addEventListener('click', () => {
    if (objTab === tab) return;
    objTab = tab;
    rowLimit = PAGE_SIZE;
    if (tableWrap) tableWrap.scrollTop = 0;
    renderObjTabs();
    renderClassChips();
    renderObjTable();
  });
}

showMoreBtn.addEventListener('click', () => {
  rowLimit += PAGE_SIZE;
  renderObjTable();
});
