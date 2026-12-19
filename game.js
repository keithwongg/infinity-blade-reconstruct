import init, {
  parse_eocd,
  parse_central_dir,
  parse_local_data_offset,
  decode_pkg_texture,
  extract_pkg_wav,
  GameRuntime,
} from './pkg/ib_web.js';

const EOCD_TAIL_MAX = 65557;
const LFH_SIZE = 30;
const SWIPE_MIN_SQ = 24 * 24;
const SAVE_KEY = 'ib_web_save_v1';
const PROLOGUE_SEEN_KEY = 'ib_web_prologue_seen_v1';
const PKG_CACHE_NAME = 'ib-apk-pkg-v1';
const AUTO_APK_URL = './infinity-blade-1-0-12.apk';
const IS_MOBILE = (
  window.matchMedia?.('(pointer: coarse)').matches
  || /Android|iPhone|iPad|iPod|Mobile/i.test(navigator.userAgent || '')
);
const TRACKS = {
  menu: 'Menu-Main.mp3',
  explore: 'Boss1A.mp3',
  victory: 'Boss1Kill.mp3',
  defeat: 'Boss4Kill-Lose.mp3',
};

// Authentic Infinity Blade story beats from Scene_1a.int & Scene_2.int paired with real APK voice WAVs
const PROLOGUE_BEATS = [
  {
    speaker: 'The God King',
    text: '“It has been many centuries since a mortal has dared challenge me. I commend you for your bravery. Tell me, Hero… what do you call yourself?”',
    pkg: 'battle_10ft_scene01_loc_int.xxx',
    wav: 'GK_Sc1Ln1',
    dur: 6800,
  },
  {
    speaker: 'The Ancestor',
    text: '“I am the voice of freedom — and I will end your tyranny and bring peace to this land!”',
    pkg: 'battle_10ft_scene01_loc_int.xxx',
    wav: 'KN_Sc1Ln2',
    dur: 5400,
  },
  {
    speaker: 'The God King',
    text: '“The Infinity Blade. The god killer. It took me millennia to find this, to unravel its secrets. Finally, after all this time, I can begin…”',
    pkg: 'battle_10ft_scene01_loc_int.xxx',
    wav: 'GK_Sc1Ln6',
    dur: 7600,
  },
  {
    speaker: 'The God King',
    text: '“The blade has tasted your blood, and now contains your essence, your prowess. Ah… a strong bloodline indeed — your progeny will serve me well.”',
    pkg: 'battle_10ft_scene01_loc_int.xxx',
    wav: 'GK_Sc1Ln7',
    dur: 7200,
  },
  {
    card: true,
    eyebrow: '20 Years Later',
    title: 'Bloodline {BL}',
    speaker: 'Siris',
    text: '“Father, I will avenge you.”',
    pkg: 'birthright_p_loc_int.xxx',
    wav: 'KN_Sc2aLn1-01',
    dur: 3800,
  },
];

// Authentic Throne Room Choice & Endings (Scene_3..Scene_7a from Battle_6ft_GodKing_LOC_INT.xxx)
const GOD_KING_OFFER_BEATS = [
  {
    speaker: 'The God King',
    text: '“Of all those who have dared to face me, you are the first to prove worthy. So I offer you a choice, noble warrior — join me, and learn the true meaning of power. You need not perish this day.”',
    pkg: 'battle_6ft_godking_loc_int.xxx',
    wav: 'GK_Sc4Ln1',
    dur: 11200,
  },
];

const GOD_KING_REFUSE_BEATS = [
  {
    speaker: 'The God King',
    text: '“Impudent child! How dare you refuse the will of the Deathless! You will now feel the full power of my wrath!”',
    pkg: 'battle_6ft_godking_loc_int.xxx',
    wav: 'GK_Sc6Ln2',
    dur: 6800,
  },
];

const GOD_KING_KNEEL_BEATS = [
  {
    speaker: 'The God King',
    text: '“Excellent — you have chosen wisely. I was once a mere mortal, as you are now — but as you will come to learn, there are more powerful beings in this world than I. Deathless ones who have grown too powerful, too corrupt — together we will vanquish them all.”',
    pkg: 'battle_6ft_godking_loc_int.xxx',
    wav: 'GK_Sc5Ln1',
    dur: 14500,
  },
  {
    card: true,
    eyebrow: 'Dark Ending Unlocked',
    title: 'Champion of the Deathless',
    speaker: 'The Bloodline Endures',
    text: 'You knelt before the God King and took your place at his side. Your descendants rise anew in Bloodline {BL}.',
    dur: 4200,
  },
];

const GOD_KING_VICTORY_BEATS = [
  {
    speaker: 'The God King',
    text: '“Gwaugh… Impossible! I am… immortal…!”',
    pkg: 'battle_6ft_godking_loc_int.xxx',
    wav: 'GK_Sc7Ln1',
    dur: 6200,
  },
  {
    speaker: 'The God King',
    text: '“You… you don’t know what you’ve done. This world contains… far greater danger… than you could imagine. They’ll be coming for YOU now…”',
    pkg: 'battle_6ft_godking_loc_int.xxx',
    wav: 'GK_Sc7Ln2',
    dur: 11500,
  },
  {
    card: true,
    eyebrow: 'The Infinity Blade Claimed',
    title: 'Secret Vault Unlocked',
    speaker: 'Beneath the Citadel',
    text: 'The God King has fallen, and the Infinity Blade is yours. A hidden seal beneath the Dungeon now opens to the Deathless Kings…',
    dur: 4400,
  },
];

const GOD_KING_DEFEAT_BEATS = [
  {
    speaker: 'The God King',
    text: '“No mere mortal can defeat one of the Deathless!”',
    pkg: 'battle_6ft_godking_loc_int.xxx',
    wav: 'GK_Sc3v1Ln1',
    dur: 3800,
  },
  {
    speaker: 'The God King',
    text: '“Perhaps your descendants will fare better.”',
    pkg: 'battle_6ft_godking_loc_int.xxx',
    wav: 'GK_Sc3v1Ln4',
    dur: 3600,
  },
  {
    card: true,
    eyebrow: '20 Years Later',
    title: 'Bloodline {BL}',
    speaker: 'Siris',
    text: '“Father, I will avenge you.”',
    pkg: 'birthright_p_loc_int.xxx',
    wav: 'KN_Sc2aLn1-01',
    dur: 3600,
  },
];

// Authentic Deathless Kings Secret Vault & Dark Lab Voiced Cutscenes (Scene_DLC_*.int)
const VAULT_INTRO_SCENES = {
  '10ft_sns_faun': [
    {
      speaker: 'Siris',
      text: '“Who are you? Why are you imprisoned here?”',
      pkg: 'battle_10ft_deathless_loc_int.xxx',
      wav: 'knight_talktofaun_01',
      dur: 3600,
    },
    {
      speaker: 'Ealoseum',
      text: '“He’s found a way, hasn’t he?”',
      pkg: 'birthright_p_loc_int.xxx',
      wav: 'faun_introspeech_01',
      dur: 3200,
    },
    {
      speaker: 'Ealoseum',
      text: '“That blade you hold — do you know what it means? What it’s capable of?”',
      pkg: 'battle_10ft_deathless_loc_int.xxx',
      wav: 'faun_introspeech_02',
      dur: 6200,
    },
    {
      speaker: 'Ealoseum',
      text: '“No — I see that you are merely a puppet. Come then — it is time for one of us to truly die.”',
      pkg: 'battle_10ft_deathless_loc_int.xxx',
      wav: 'faun_introspeech_03',
      dur: 7200,
    },
  ],
  '10ft_2sword_ninja': [
    {
      speaker: 'Kuero',
      text: '“Foolish mortal! You have sealed your doom in coming here.”',
      pkg: 'battle_10ft2sw_deathless_loc_int.xxx',
      wav: 'ninja_introspeech_01',
      dur: 5600,
    },
  ],
  '10ft_sns_mech': [
    {
      speaker: 'Zero Mech',
      text: '“You have entered the sacred chamber of your God. You have fulfilled your purpose. Return the blade and accept death as your reward.”',
      pkg: 'birthright_p_loc_int.xxx',
      wav: 'mech_introspeech_01',
      dur: 10200,
    },
  ],
  '6ft_sns_zero': [
    {
      speaker: 'Siris',
      text: '“Wha… Who are you!?”',
      pkg: 'birthright_p_loc_int.xxx',
      wav: 'knight_talktozero_01',
      dur: 2800,
    },
    {
      speaker: 'The Dark Ancestor',
      text: '“Heh — the bloodline has indeed grown strong. You are most impressive.”',
      pkg: 'birthright_p_loc_int.xxx',
      wav: 'zero_introspeech_01',
      dur: 5400,
    },
    {
      speaker: 'The Dark Ancestor',
      text: '“Our kin have served the God King well. We have tempered the Blade, and proven its power by killing the Deathless imprisoned here.”',
      pkg: 'birthright_p_loc_int.xxx',
      wav: 'zero_introspeech_02',
      dur: 7200,
    },
    {
      speaker: 'Siris',
      text: '“WHO ARE YOU!!!”',
      pkg: 'birthright_p_loc_int.xxx',
      wav: 'knight_talktozero_02',
      dur: 2400,
    },
    {
      speaker: 'The Dark Ancestor',
      text: '“I was… chosen. Offered a choice. I chose to serve — to taste immortality, to unlock the power of the sword and return it to our Master.”',
      pkg: 'birthright_p_loc_int.xxx',
      wav: 'zero_introspeech_03',
      dur: 9200,
    },
    {
      speaker: 'Siris',
      text: '“The God King is dead — killed by this very blade!”',
      pkg: 'birthright_p_loc_int.xxx',
      wav: 'knight_talktozero_03',
      dur: 3800,
    },
    {
      speaker: 'The Dark Ancestor',
      text: '“Hmph. You are a fool, blind to the truth of the world around you.”',
      pkg: 'birthright_p_loc_int.xxx',
      wav: 'zero_introspeech_04',
      dur: 5200,
    },
    {
      speaker: 'Siris',
      text: '“You are a traitor! To our blood, our calling… OUR PEOPLE! This ends NOW!”',
      pkg: 'battle_6ft_zero_loc_int.xxx',
      wav: 'knight_talktozero_04',
      dur: 8400,
    },
  ],
};

const TRUE_ENDING_BEATS = [
  {
    speaker: 'The Dark Ancestor',
    text: '“He… he will find you. He will claim what is rightfully his. And when he gets it, he will be… unstoppable.”',
    pkg: 'battle_6ft_zero_loc_int.xxx',
    wav: 'zero_deathspeech',
    dur: 14500,
  },
  {
    speaker: 'Siris',
    text: '“When he comes — I’ll be waiting.”',
    pkg: 'battle_6ft_zero_loc_int.xxx',
    wav: 'knight_talktozero_05',
    dur: 4200,
  },
  {
    card: true,
    eyebrow: 'True Ending Unlocked',
    title: 'The Deathless Broken',
    speaker: 'Bloodline {BL} Dawns',
    text: 'All imprisoned Deathless Kings and the Dark Ancestor have fallen. The true battle for the world has only begun…',
    dur: 4800,
  },
];

const $ = (id) => document.getElementById(id);
const canvas = $('viewport');
const vfxCanvas = $('vfx-canvas');
const vfxCtx = vfxCanvas.getContext('2d');
const loadingBanner = $('loading-banner');
const errorToast = $('error-toast');

// Phase containers
const titleScreen = $('title-screen');
const titleLogoImg = $('title-logo-img');
const titleLogoFallback = $('title-logo-fallback');
const titleSub = $('title-sub');
const btnBeginStory = $('btn-begin-story');
const btnTitleChar = $('btn-title-character');
const btnTitlePrologue = $('btn-title-prologue');
const btnTitleMute = $('btn-title-mute');
const apkDropBar = $('apk-drop-bar');
const apkInput = $('apk-input');
const apkStatus = $('apk-status');

const storyLayer = $('story-layer');
const bloodlineCard = $('bloodline-card');
const bloodlineCardEyebrow = $('bloodline-card-eyebrow');
const bloodlineCardTitle = $('bloodline-card-title');
const storyChoicesEl = $('story-choices');
const subtitleBox = $('subtitle-box');
const subtitleSpeaker = $('subtitle-speaker');
const subtitleText = $('subtitle-text');
const skipStoryBtn = $('skip-story-btn');

const bossIntroBanner = $('boss-intro-banner');
const introBossPortrait = $('intro-boss-portrait');
const introBossTitle = $('intro-boss-title');
const introBossSub = $('intro-boss-sub');

const exploreHud = $('explore-hud');
const exploreBloodline = $('explore-bloodline');
const exploreStageName = $('explore-stage-name');
const exploreTip = $('explore-tip');
const exploreVaultBtn = $('explore-vault-btn');
const exploreCharBtn = $('explore-char-btn');
const exploreMuteBtn = $('explore-mute-btn');
const exploreTitleBtn = $('explore-title-btn');

const combatHud = $('combat-hud');
const heroLvlLabel = $('hero-lvl-label');
const playerHpFill = $('player-hp-fill');
const playerHpText = $('player-hp-text');
const btnSuper = $('btn-super');
const superEmptyImg = $('super-empty-img');
const superFullImg = $('super-full-img');
const btnMagic = $('btn-magic');
const magicEmptyImg = $('magic-empty-img');
const magicFullImg = $('magic-full-img');
const magicLabel = $('magic-label');
const bossNameEl = $('boss-name');
const bossHpFill = $('boss-hp-fill');
const bossHpText = $('boss-hp-text');
const hudBossPortrait = $('hud-boss-portrait');
const combatCharBtn = $('combat-char-btn');
const combatMuteBtn = $('combat-mute-btn');
const calloutEl = $('callout');

const controlsEl = $('controls');
const btnDodgeLeft = $('btn-dodge-left');
const btnBlock = $('btn-block');
const shieldBtnImg = $('shield-btn-img');
const shieldLabelEl = $('shield-label');
const shieldFill = $('shield-fill');
const btnDodgeRight = $('btn-dodge-right');

const resultBanner = $('result-banner');
const resultTitle = $('result-title');
const resultSub = $('result-sub');
const resultRewards = $('result-rewards');
const btnResultVault = $('btn-result-vault');
const btnResultContinue = $('btn-result-continue');
const btnResultChar = $('btn-result-character');

const charDrawer = $('character-drawer');
const closeDrawerBtn = $('close-drawer-btn');
const drawerStrip = $('drawer-strip');
const drawerBody = $('drawer-body');
const backendPill = $('backend-pill');
const catBtns = [...document.querySelectorAll('.cat-btn')];
const bgm = $('bgm');

// Runtime state
let wasmReady = null;
let game = null;
let renderedW = 0;
let renderedH = 0;
let cssW = 1;
let cssH = 1;
let lastFrameTime = 0;
let rafRunning = false;

// High-level phase: 'title' | 'prologue' | 'explore' | 'intro' | 'duel' | 'result'
let appPhase = 'title';
let phaseBeforeDrawer = 'title';
let drawerOpen = false;
let activeDrawerCat = 'sword';
let catalog = null;
let campaign = null;
let currentPlan = null;
let lastSnap = null;
let freeDuelBossVal = '';
let freeDuelArenaVal = '';

// Async tokens
let apkToken = 0;
let streamToken = 0;
let heroStreamToken = 0;
let navToken = 0;
let storyToken = 0;
let prefetchToken = 0;
let prefetchTimer = 0;
let activeStorySkip = null;
let voiceToken = 0;
let activeVoiceSrc = null;

// APK source & caches
let apkSource = null;
let pkgCachePromise = null;
const inFlightEntryReads = new Map();
let apkEntriesByLowerBase = new Map();
let apkEntriesByLowerPath = new Map();
let apkMp3s = new Map();
let loadedArenaPkg = '';
let loadedBossPkg = '';
let loadedSlots = new Map();
let heroAnimsLoaded = false;
let heroAnimsPromise = null;
let heroEquipPromise = null;
let heroEquipKey = '';

// Real APK UI Art caches (decoded from B_UI.xxx, B_FrontEnd.xxx, B_UI_Boss.xxx, B_ItemIcons_SF.xxx)
const uiArt = {
  titleLogo: null,
  shieldNormal: null,
  shieldBlocking: null,
  shieldBroken: null,
  superEmpty: null,
  superFull: null,
  magicEmpty: null,
  magicFull: null,
};
const bossPortraitUrls = new Map();
let itemIconsPkgBytes = null;
const itemIconSheetCanvases = new Map();
const itemIconCropUrls = new Map();

// Audio state
let muted = false;
let audioCtx = null;
let masterGain = null;
let noiseBuf = null;
const wavCache = new Map();
let musicToken = 0;
let desiredTrack = TRACKS.menu;
let activeMusicUrl = null;
let activeTrackKey = '';
let activeMusicApk = 0;

// Input & Callout state
let prevSnapCallout = '';
let calloutUntil = 0;
let calloutVisible = false;
let errorTimer = 0;

let pointerId = null;
let ptrStartX = 0;
let ptrStartY = 0;
let ptrLastX = 0;
let ptrLastY = 0;
let ptrMovedSq = 0;
let blockPointerId = null;
const blockKeys = new Set();
let blockingSent = false;

// Rich 2D VFX Particle / Ring / Slash Trail / Floating Pickup State
const vfxRings = [];
const vfxSparks = [];
const vfxFloats = [];
const slashStrokes = []; // { pts: [{x, y}], life, maxLife }
let activeSlashStroke = []; // live pointer drag polyline

const errMsg = (e) => e?.message || String(e);
const setLoading = (msg) => { loadingBanner.textContent = msg || ''; };
const clampPct = (v, max) => Math.max(0, Math.min(100, (v / (max || 1)) * 100));
const nextPaint = () => new Promise((resolve) => {
  if (document.hidden || typeof requestAnimationFrame !== 'function') {
    setTimeout(resolve, 0);
  } else {
    requestAnimationFrame(() => setTimeout(resolve, 0));
  }
});

function setError(msg) {
  clearTimeout(errorTimer);
  errorToast.textContent = msg || '';
  if (msg) {
    errorTimer = setTimeout(() => { errorToast.textContent = ''; }, 5500);
  }
}

function romanBloodline(n) {
  const num = Math.max(1, Math.min(99, Number(n) || 1));
  const vals = [[50, 'L'], [40, 'XL'], [10, 'X'], [9, 'IX'], [5, 'V'], [4, 'IV'], [1, 'I']];
  let rem = num;
  let out = '';
  for (const [v, s] of vals) {
    while (rem >= v) { out += s; rem -= v; }
  }
  return out;
}

function ensureWasm() {
  wasmReady ??= init().catch((e) => {
    wasmReady = null;
    throw e;
  });
  return wasmReady;
}

function syncCanvasSize(notifyWasm) {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const vv = window.visualViewport;
  cssW = Math.max(1, Math.round(canvas.clientWidth || vv?.width || window.innerWidth || 1));
  cssH = Math.max(1, Math.round(canvas.clientHeight || vv?.height || window.innerHeight || 1));
  const w = Math.max(1, Math.round(cssW * dpr));
  const h = Math.max(1, Math.round(cssH * dpr));

  if (vfxCanvas.width !== w || vfxCanvas.height !== h) {
    vfxCanvas.width = w;
    vfxCanvas.height = h;
    vfxCtx?.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  if (w === renderedW && h === renderedH) return;
  if (notifyWasm && game) {
    renderedW = w;
    renderedH = h;
    game.resize(w, h);
  } else if (!game) {
    if (canvas.width !== w) canvas.width = w;
    if (canvas.height !== h) canvas.height = h;
  }
}

// --- APK Byte Sources (HTTP Range + File.slice) & Persistent Cache API ---

function makeFileSource(file) {
  return {
    name: file.name,
    size: file.size,
    isRemote: false,
    async slice(start, len) {
      if (start < 0 || len < 0 || start + len > file.size) {
        throw new Error(`APK slice out of bounds (${start}+${len} > ${file.size})`);
      }
      return new Uint8Array(await file.slice(start, start + len).arrayBuffer());
    },
    async toObjectUrl(start, len, mime) {
      return URL.createObjectURL(file.slice(start, start + len, mime));
    },
  };
}

function makeRangeSource(url, size, name) {
  return {
    name,
    size,
    isRemote: true,
    async slice(start, len) {
      if (len === 0) return new Uint8Array(0);
      if (start < 0 || len < 0 || start + len > size) {
        throw new Error(`Range slice out of bounds (${start}+${len} > ${size})`);
      }
      const res = await fetch(url, {
        headers: { Range: `bytes=${start}-${start + len - 1}` },
      });
      if (res.status !== 206 && res.status !== 200) {
        throw new Error(`HTTP Range failed (${res.status}) for ${name}`);
      }
      return new Uint8Array(await res.arrayBuffer());
    },
    async toObjectUrl(start, len, mime) {
      const bytes = await this.slice(start, len);
      return URL.createObjectURL(new Blob([bytes], { type: mime }));
    },
  };
}

function getPkgCache() {
  if (pkgCachePromise) return pkgCachePromise;
  if (typeof caches === 'undefined') {
    pkgCachePromise = Promise.resolve(null);
    return pkgCachePromise;
  }
  pkgCachePromise = caches.open(PKG_CACHE_NAME).catch(() => null);
  return pkgCachePromise;
}

function pkgCacheKey(src, entry) {
  return `${src.size}:${entry.local_header_offset}:${entry.uncompressed_size}`;
}

function pkgCacheUrl(src, entry) {
  return new URL(
    `./_ib_pkg_cache/${src.size}/${entry.local_header_offset}/${entry.uncompressed_size}`,
    window.location.href,
  ).href;
}

async function writePkgCache(cacheUrl, bytes) {
  const cache = await getPkgCache();
  if (!cache) return;
  const makeResp = () => new Response(bytes, {
    headers: {
      'Content-Type': 'application/octet-stream',
      'Content-Length': String(bytes.byteLength),
    },
  });
  try {
    await cache.put(cacheUrl, makeResp());
  } catch {
    try {
      const keys = await cache.keys();
      for (const k of keys.slice(0, 4)) await cache.delete(k);
      await cache.put(cacheUrl, makeResp());
    } catch {}
  }
}

async function readZipEntryBytes(src, entry) {
  if (!src || !entry) return null;
  if (entry.method !== 0) {
    throw new Error(`${entry.name}: expected STORE entry (got method ${entry.method})`);
  }
  const readDirect = async () => {
    const lfh = await src.slice(entry.local_header_offset, LFH_SIZE);
    const dataOff = parse_local_data_offset(lfh, entry.local_header_offset);
    return src.slice(dataOff, entry.uncompressed_size);
  };
  if (!src.isRemote) return readDirect();

  const key = pkgCacheKey(src, entry);
  const existing = inFlightEntryReads.get(key);
  if (existing) return existing;

  const task = (async () => {
    const cacheUrl = pkgCacheUrl(src, entry);
    const cache = await getPkgCache();
    if (cache) {
      try {
        const hit = await cache.match(cacheUrl);
        if (hit) {
          const buf = await hit.arrayBuffer();
          if (buf.byteLength === entry.uncompressed_size) {
            return new Uint8Array(buf);
          }
          cache.delete(cacheUrl).catch(() => {});
        }
      } catch {}
    }
    const bytes = await readDirect();
    if (bytes.byteLength === entry.uncompressed_size) {
      await writePkgCache(cacheUrl, bytes);
    }
    return bytes;
  })().finally(() => {
    if (inFlightEntryReads.get(key) === task) {
      inFlightEntryReads.delete(key);
    }
  });
  inFlightEntryReads.set(key, task);
  return task;
}

async function prefetchZipEntry(src, entry) {
  if (!src?.isRemote || !entry || entry.method !== 0) return;
  const key = pkgCacheKey(src, entry);
  if (inFlightEntryReads.has(key)) return;
  const cache = await getPkgCache();
  if (!cache) return;
  const cacheUrl = pkgCacheUrl(src, entry);
  try {
    const hit = await cache.match(cacheUrl);
    if (hit && Number(hit.headers.get('content-length') || 0) === entry.uncompressed_size) {
      return;
    }
  } catch {}
  await readZipEntryBytes(src, entry).catch(() => {});
}

function findEntryBySuffix(suffix) {
  const low = suffix.toLowerCase();
  for (const [path, entry] of apkEntriesByLowerPath) {
    if (path.endsWith(low)) return entry;
  }
  return null;
}

function findEntryByBase(baseName) {
  if (!baseName) return null;
  return apkEntriesByLowerBase.get(baseName.toLowerCase()) || null;
}

// --- Real UE3 UI Texture & Item Icon Decoding ---

function decodeTexPayload(raw) {
  if (!raw || raw.length < 8) return null;
  const view = new DataView(raw.buffer, raw.byteOffset, 8);
  const w = view.getUint32(0, true);
  const h = view.getUint32(4, true);
  if (!w || !h || raw.length < 8 + w * h * 4) return null;
  return { w, h, rgba: new Uint8ClampedArray(raw.buffer, raw.byteOffset + 8, w * h * 4) };
}

function rgbaToCanvas(w, h, rgba, trimTransparent = false) {
  let x0 = 0, y0 = 0, x1 = w - 1, y1 = h - 1;
  if (trimTransparent) {
    let found = false;
    x0 = w; y0 = h; x1 = 0; y1 = 0;
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        if (rgba[(y * w + x) * 4 + 3] > 14) {
          if (x < x0) x0 = x;
          if (x > x1) x1 = x;
          if (y < y0) y0 = y;
          if (y > y1) y1 = y;
          found = true;
        }
      }
    }
    if (!found) { x0 = 0; y0 = 0; x1 = w - 1; y1 = h - 1; }
  }
  const cw = Math.max(1, x1 - x0 + 1);
  const ch = Math.max(1, y1 - y0 + 1);
  const full = document.createElement('canvas');
  full.width = w;
  full.height = h;
  const fctx = full.getContext('2d');
  fctx.putImageData(new ImageData(rgba, w, h), 0, 0);
  if (cw === w && ch === h) return full;
  const out = document.createElement('canvas');
  out.width = cw;
  out.height = ch;
  out.getContext('2d').drawImage(full, x0, y0, cw, ch, 0, 0, cw, ch);
  return out;
}

function decodeUiDataUrl(pkgBytes, texName, maxDim = 512, trim = true) {
  try {
    const raw = decode_pkg_texture(pkgBytes, texName, maxDim);
    const dec = decodeTexPayload(raw);
    if (!dec) return null;
    return rgbaToCanvas(dec.w, dec.h, dec.rgba, trim).toDataURL('image/png');
  } catch {
    return null;
  }
}

async function streamAuthenticUiArt(myApk) {
  if (!apkSource || myApk !== apkToken) return;
  try {
    const [feBytes, uiBytes, bossUiBytes] = await Promise.all([
      readZipEntryBytes(apkSource, findEntryByBase('b_frontend.xxx')),
      readZipEntryBytes(apkSource, findEntryByBase('b_ui.xxx')),
      readZipEntryBytes(apkSource, findEntryByBase('b_ui_boss.xxx')),
    ]);
    if (myApk !== apkToken) return;

    if (feBytes) {
      uiArt.titleLogo = decodeUiDataUrl(feBytes, 'T_Title', IS_MOBILE ? 512 : 1024, true);
      if (uiArt.titleLogo) {
        titleLogoImg.src = uiArt.titleLogo;
        titleLogoImg.hidden = false;
        titleLogoFallback.hidden = true;
      }
    }
    if (uiBytes) {
      uiArt.shieldNormal = decodeUiDataUrl(uiBytes, 'shield_button', 256, true);
      uiArt.shieldBlocking = decodeUiDataUrl(uiBytes, 'shield_blocking', 256, true);
      uiArt.shieldBroken = decodeUiDataUrl(uiBytes, 'broken_shield', 256, true);
      uiArt.superEmpty = decodeUiDataUrl(uiBytes, 'super_attack_empty', 256, true);
      uiArt.superFull = decodeUiDataUrl(uiBytes, 'super_attack_full', 256, true);
      uiArt.magicEmpty = decodeUiDataUrl(uiBytes, 'rage_empty', 256, true);
      uiArt.magicFull = decodeUiDataUrl(uiBytes, 'rage_full', 256, true);
      applyRealHudArt();
    }
    if (bossUiBytes) {
      // Decode all boss portraits in B_UI_Boss.xxx lazily or right away (only 350 KB total!)
      const known = [
        '6ft_SnS_IronGuard', '6ft_SnS_DarkLord', '6ft_SnS_Fencer', '6ft_SnS_Hero',
        '10ft_SnS_BlackKnight', '10ft_SnS_Antler', '10ft_SnS_Faun', '10ft_SnS_Ghoul',
        '10ft_SnS_Mech', '10ft_SnS_Mohawk', '10ft_2Sword_Jester', '10ft_2Sword_Ninja',
        '10ft_2Sword_Roman', '15ft_2H_Executioner', '15ft_2H_Golem', '15ft_2h_Rancor',
        '15ft_2H_Troll', '15ft_2H_Warden',
      ];
      for (const name of known) {
        const url = decodeUiDataUrl(bossUiBytes, name, 256, false);
        if (url) bossPortraitUrls.set(name.toLowerCase(), url);
      }
      syncBossPortrait(lastSnap?.boss_id || currentPlan?.boss_id || campaign?.next_boss_id);
    }
  } catch {}
}

function applyRealHudArt() {
  if (uiArt.shieldNormal) {
    shieldBtnImg.src = uiArt.shieldNormal;
    shieldBtnImg.hidden = false;
    btnBlock.classList.add('has-art');
  }
  if (uiArt.superEmpty && uiArt.superFull) {
    superEmptyImg.src = uiArt.superEmpty;
    superEmptyImg.hidden = false;
    superFullImg.src = uiArt.superFull;
    superFullImg.hidden = false;
    btnSuper.classList.add('has-art');
  }
  if (uiArt.magicEmpty && uiArt.magicFull) {
    magicEmptyImg.src = uiArt.magicEmpty;
    magicEmptyImg.hidden = false;
    magicFullImg.src = uiArt.magicFull;
    magicFullImg.hidden = false;
    btnMagic.classList.add('has-art');
  }
}

function lookupBossPortrait(bossId) {
  if (!bossId) return null;
  const low = bossId.toLowerCase();
  if (bossPortraitUrls.has(low)) return bossPortraitUrls.get(low);
  if (low.includes('zero')) {
    return bossPortraitUrls.get('6ft_sns_hero') || bossPortraitUrls.get('6ft_sns_darklord') || null;
  }
  // Fallback match by suffix/archetype
  const tail = low.split('_').pop();
  for (const [k, url] of bossPortraitUrls) {
    if (tail && k.includes(tail)) return url;
  }
  if (low.startsWith('15ft')) return bossPortraitUrls.get('15ft_2h_warden') || null;
  if (low.startsWith('10ft_2sword')) return bossPortraitUrls.get('10ft_2sword_roman') || null;
  if (low.startsWith('10ft')) return bossPortraitUrls.get('10ft_sns_blackknight') || null;
  return bossPortraitUrls.get('6ft_sns_ironguard') || null;
}

function syncBossPortrait(bossId) {
  const url = lookupBossPortrait(bossId);
  if (url) {
    hudBossPortrait.src = url;
    hudBossPortrait.hidden = false;
    introBossPortrait.src = url;
    introBossPortrait.hidden = false;
  } else {
    hudBossPortrait.hidden = true;
    introBossPortrait.hidden = true;
  }
}

async function ensureItemIconsLoaded(myApk) {
  if (itemIconsPkgBytes || !apkSource || myApk !== apkToken) return;
  const entry = findEntryByBase('b_itemicons_sf.xxx');
  if (!entry) return;
  try {
    const bytes = await readZipEntryBytes(apkSource, entry);
    if (myApk === apkToken && bytes) {
      itemIconsPkgBytes = bytes;
    }
  } catch {}
}

function getItemIconUrl(item) {
  if (!item?.icon_tex || !itemIconsPkgBytes) return null;
  const uv = item.icon_uv || [0, 0, 256, 256];
  const cropKey = `${item.icon_tex}:${uv.join(',')}`;
  if (itemIconCropUrls.has(cropKey)) return itemIconCropUrls.get(cropKey);

  let sheet = itemIconSheetCanvases.get(item.icon_tex);
  if (sheet === undefined) {
    try {
      const raw = decode_pkg_texture(itemIconsPkgBytes, item.icon_tex, 512);
      const dec = decodeTexPayload(raw);
      sheet = dec ? rgbaToCanvas(dec.w, dec.h, dec.rgba, false) : null;
    } catch {
      sheet = null;
    }
    itemIconSheetCanvases.set(item.icon_tex, sheet);
  }
  if (!sheet) return null;

  const [u, v, ul, vl] = uv;
  const sx = Math.min(sheet.width - 1, Math.max(0, u));
  const sy = Math.min(sheet.height - 1, Math.max(0, v));
  const sw = Math.max(1, Math.min(sheet.width - sx, ul || sheet.width));
  const sh = Math.max(1, Math.min(sheet.height - sy, vl || sheet.height));
  const c = document.createElement('canvas');
  c.width = 64;
  c.height = 64;
  const ctx = c.getContext('2d');
  const scale = Math.min(60 / sw, 60 / sh);
  const dw = sw * scale;
  const dh = sh * scale;
  ctx.drawImage(sheet, sx, sy, sw, sh, (64 - dw) / 2, (64 - dh) / 2, dw, dh);
  const url = c.toDataURL('image/png');
  itemIconCropUrls.set(cropKey, url);
  return url;
}

// --- Web Audio (Real APK RIFF WAV SFX, Voiced Story Dialog & Synth Accents) ---

function unlockAudio() {
  const Ctx = window.AudioContext || window.webkitAudioContext;
  if (Ctx && !audioCtx) {
    try {
      audioCtx = new Ctx();
      masterGain = audioCtx.createGain();
      masterGain.gain.value = muted ? 0 : 0.45;
      masterGain.connect(audioCtx.destination);
      const len = Math.floor(audioCtx.sampleRate * 0.5);
      noiseBuf = audioCtx.createBuffer(1, len, audioCtx.sampleRate);
      const data = noiseBuf.getChannelData(0);
      for (let i = 0; i < len; i++) data[i] = Math.random() * 2 - 1;
    } catch {
      audioCtx = null;
    }
  }
  if (audioCtx?.state === 'suspended') audioCtx.resume().catch(() => {});
  if (!muted && activeMusicUrl && bgm.paused) bgm.play().catch(() => {});
}

function stopVoice() {
  ++voiceToken;
  if (activeVoiceSrc) {
    try { activeVoiceSrc.stop(); } catch {}
    activeVoiceSrc = null;
  }
}

async function playApkVoiceLine(pkgBase, wavName, expectedStoryToken = null) {
  if (muted || !apkSource || !audioCtx) return;
  const entry = findEntryByBase(pkgBase);
  if (!entry) return;
  const myApk = apkToken;
  const myVoice = ++voiceToken;
  try {
    const cacheKey = `voice:${pkgBase}:${wavName}`;
    let decoded = wavCache.get(cacheKey);
    if (!decoded) {
      const pkgBytes = await readZipEntryBytes(apkSource, entry);
      if (myApk !== apkToken || myVoice !== voiceToken) return;
      if (expectedStoryToken !== null && expectedStoryToken !== storyToken) return;
      if (!pkgBytes) return;
      const wavBytes = extract_pkg_wav(pkgBytes, wavName);
      if (!wavBytes || wavBytes.length < 44) return;
      decoded = await audioCtx.decodeAudioData(wavBytes.slice().buffer);
      if (wavCache.size > 80) wavCache.clear();
      wavCache.set(cacheKey, decoded);
    }
    if (myApk !== apkToken || myVoice !== voiceToken) return;
    if (expectedStoryToken !== null && expectedStoryToken !== storyToken) return;
    if (muted || !audioCtx || !masterGain) return;
    if (activeVoiceSrc) {
      try { activeVoiceSrc.stop(); } catch {}
      activeVoiceSrc = null;
    }
    const src = audioCtx.createBufferSource();
    src.buffer = decoded;
    const vg = audioCtx.createGain();
    vg.gain.value = 1.45;
    src.connect(vg);
    vg.connect(masterGain);
    activeVoiceSrc = src;
    src.onended = () => { if (activeVoiceSrc === src) activeVoiceSrc = null; };
    src.start();
  } catch {}
}

function playTone(type, f0, f1, dur, vol, delay = 0) {
  if (!audioCtx || !masterGain || muted) return;
  const t = audioCtx.currentTime + delay;
  const osc = audioCtx.createOscillator();
  const g = audioCtx.createGain();
  osc.type = type;
  osc.frequency.setValueAtTime(f0, t);
  if (f1 !== f0) osc.frequency.exponentialRampToValueAtTime(Math.max(20, f1), t + dur);
  g.gain.setValueAtTime(Math.max(0.0001, vol), t);
  g.gain.exponentialRampToValueAtTime(0.0001, t + dur);
  osc.connect(g);
  g.connect(masterGain);
  osc.start(t);
  osc.stop(t + dur + 0.01);
}

function playNoise(filterType, f0, f1, q, dur, vol, delay = 0) {
  if (!audioCtx || !masterGain || !noiseBuf || muted) return;
  const t = audioCtx.currentTime + delay;
  const src = audioCtx.createBufferSource();
  src.buffer = noiseBuf;
  const filter = audioCtx.createBiquadFilter();
  filter.type = filterType;
  filter.Q.value = q;
  filter.frequency.setValueAtTime(f0, t);
  if (f1 !== f0) filter.frequency.exponentialRampToValueAtTime(Math.max(40, f1), t + dur);
  const g = audioCtx.createGain();
  g.gain.setValueAtTime(Math.max(0.0001, vol), t);
  g.gain.exponentialRampToValueAtTime(0.0001, t + dur);
  src.connect(filter);
  filter.connect(g);
  g.connect(masterGain);
  src.start(t);
  src.stop(t + dur + 0.01);
}

function playSynthSfx(ev) {
  switch (ev) {
    case 'Slash':
      playNoise('bandpass', 2400, 620, 1.8, 0.09, 0.22);
      break;
    case 'Hit':
      playTone('sine', 165, 52, 0.13, 0.45);
      playNoise('bandpass', 1100, 380, 1.2, 0.1, 0.28);
      break;
    case 'MegaHit':
    case 'UltraHit':
      playTone('sine', 140, 36, 0.24, 0.65);
      playTone('triangle', 520, 880, 0.2, 0.26, 0.02);
      break;
    case 'GuardClang':
      playTone('square', 1120, 820, 0.09, 0.14);
      playTone('triangle', 1640, 1180, 0.11, 0.16);
      break;
    case 'PerfectParry':
    case 'SwordClash':
    case 'ClashWin':
      playNoise('highpass', 3400, 1800, 1.6, 0.09, 0.30);
      playTone('triangle', 920, 910, 0.38, 0.34);
      playTone('sine', 1380, 1370, 0.44, 0.26, 0.015);
      break;
    case 'Blocked':
      playTone('sine', 190, 68, 0.14, 0.44);
      playNoise('lowpass', 950, 300, 1.0, 0.1, 0.24);
      break;
    case 'ShieldBreak':
      playNoise('bandpass', 1500, 240, 0.7, 0.32, 0.5);
      playTone('sawtooth', 360, 68, 0.34, 0.3);
      break;
    case 'Dodged':
      playNoise('bandpass', 380, 1350, 2.2, 0.12, 0.26);
      break;
    case 'PlayerHit':
      playTone('sine', 115, 36, 0.22, 0.6);
      playNoise('lowpass', 720, 180, 1.0, 0.18, 0.38);
      break;
    case 'SuperCast':
    case 'MagicCast':
      playTone('triangle', 320, 960, 0.32, 0.34);
      playTone('sine', 640, 1280, 0.36, 0.26, 0.04);
      break;
    case 'PickupGold':
      playTone('sine', 880, 1320, 0.18, 0.28);
      playTone('triangle', 1320, 1760, 0.22, 0.22, 0.07);
      break;
    case 'PickupPotion':
      playTone('sine', 520, 780, 0.26, 0.28);
      playTone('sine', 780, 1040, 0.3, 0.24, 0.08);
      break;
    case 'Waypoint':
      playTone('sine', 420, 640, 0.22, 0.2);
      break;
    case 'BossVictory':
      playTone('triangle', 293.66, 293.66, 0.5, 0.22, 0.0);
      playTone('triangle', 369.99, 369.99, 0.5, 0.22, 0.09);
      playTone('sine', 587.33, 587.33, 0.8, 0.26, 0.2);
      break;
    case 'PlayerDefeat':
      playTone('sawtooth', 146.83, 120, 0.5, 0.2, 0.0);
      playTone('sine', 110, 73.42, 0.8, 0.26, 0.25);
      break;
  }
}

function playSfx(ev) {
  if (muted || !audioCtx) return;
  let playedWav = false;
  if (game && !['PickupGold', 'PickupPotion', 'Waypoint'].includes(ev)) {
    try {
      const wavBytes = game.take_sfx_wav(ev);
      if (wavBytes && wavBytes.length > 44) {
        let h = 2166136261 >>> 0;
        const step = Math.max(1, Math.floor(wavBytes.length / 32));
        for (let i = 0; i < wavBytes.length; i += step) {
          h = Math.imul(h ^ wavBytes[i], 16777619) >>> 0;
        }
        const key = `${loadedBossPkg}:${ev}:${wavBytes.length}:${h}`;
        const playBuf = (buf) => {
          if (!audioCtx || !masterGain || muted) return;
          const src = audioCtx.createBufferSource();
          src.buffer = buf;
          src.connect(masterGain);
          src.start();
        };
        if (wavCache.has(key)) {
          playBuf(wavCache.get(key));
          playedWav = true;
        } else {
          const copy = wavBytes.slice().buffer;
          audioCtx.decodeAudioData(copy).then((decoded) => {
            if (wavCache.size > 80) wavCache.clear();
            wavCache.set(key, decoded);
            playBuf(decoded);
          }).catch(() => {});
          playedWav = true;
        }
      }
    } catch {}
  }
  if (!playedWav || ['PerfectParry', 'SwordClash', 'ClashWin', 'MegaHit', 'UltraHit', 'SuperCast', 'MagicCast', 'PickupGold', 'PickupPotion', 'Waypoint'].includes(ev)) {
    playSynthSfx(ev);
  }
}

function syncMuteLabels() {
  const txt = muted ? 'Muted' : 'Sound On';
  btnTitleMute.textContent = txt;
  exploreMuteBtn.textContent = txt;
  combatMuteBtn.textContent = txt;
}

function setMuted(next) {
  muted = next;
  syncMuteLabels();
  if (masterGain && audioCtx) {
    masterGain.gain.setValueAtTime(muted ? 0 : 0.45, audioCtx.currentTime);
  }
  bgm.muted = muted;
  if (muted) {
    bgm.pause();
    stopVoice();
  } else if (activeMusicUrl) {
    bgm.play().catch(() => {});
  }
}

// --- Original APK MP3 Music Loader ---

function revokeMusicUrl() {
  if (activeMusicUrl) {
    URL.revokeObjectURL(activeMusicUrl);
    activeMusicUrl = null;
  }
  activeTrackKey = '';
  activeMusicApk = 0;
}

function stopMusic() {
  bgm.pause();
  bgm.removeAttribute('src');
  bgm.load();
  revokeMusicUrl();
}

async function playTrack(trackName) {
  desiredTrack = trackName || '';
  const src = apkSource;
  const key = desiredTrack.toLowerCase();
  const entry = src && key ? apkMp3s.get(key) : null;
  if (!entry) {
    ++musicToken;
    stopMusic();
    return;
  }
  if (activeTrackKey === key && activeMusicUrl && activeMusicApk === apkToken) {
    ++musicToken;
    bgm.muted = muted;
    if (!muted && bgm.paused) bgm.play().catch(() => {});
    return;
  }
  const myApk = apkToken;
  const myMusic = ++musicToken;
  try {
    let url;
    if (src.isRemote) {
      const bytes = await readZipEntryBytes(src, entry);
      if (myMusic !== musicToken || myApk !== apkToken || !bytes) return;
      url = URL.createObjectURL(new Blob([bytes], { type: 'audio/mpeg' }));
    } else {
      const lfh = await src.slice(entry.local_header_offset, LFH_SIZE);
      if (myMusic !== musicToken || myApk !== apkToken) return;
      const dataOff = parse_local_data_offset(lfh, entry.local_header_offset);
      url = await src.toObjectUrl(dataOff, entry.uncompressed_size, 'audio/mpeg');
    }
    if (myMusic !== musicToken || myApk !== apkToken) {
      URL.revokeObjectURL(url);
      return;
    }
    revokeMusicUrl();
    activeMusicUrl = url;
    activeTrackKey = key;
    activeMusicApk = myApk;
    bgm.src = url;
    bgm.volume = 0.55;
    bgm.muted = muted;
    if (!muted) bgm.play().catch(() => {});
  } catch {
    if (myMusic === musicToken && myApk === apkToken) stopMusic();
  }
}

// --- APK Indexing & On-Demand Asset Streaming ---

async function indexApkSource(src) {
  const token = ++apkToken;
  ++streamToken;
  ++heroStreamToken;
  ++navToken;
  cancelPrefetch();
  cancelActiveStory();
  setError('');
  stopMusic();
  apkSource = null;
  apkEntriesByLowerBase.clear();
  apkEntriesByLowerPath.clear();
  apkMp3s.clear();
  loadedArenaPkg = '';
  loadedBossPkg = '';
  loadedSlots.clear();
  heroAnimsLoaded = false;
  heroAnimsPromise = null;
  heroEquipPromise = null;
  heroEquipKey = '';
  wavCache.clear();
  bossPortraitUrls.clear();
  itemIconsPkgBytes = null;
  itemIconSheetCanvases.clear();
  itemIconCropUrls.clear();
  apkStatus.textContent = `Indexing ${src.name}…`;
  setLoading(`Indexing ${src.name}…`);

  try {
    await ensureWasm();
    if (token !== apkToken) return;

    const tailLen = Math.min(src.size, EOCD_TAIL_MAX);
    const tail = await src.slice(src.size - tailLen, tailLen);
    if (token !== apkToken) return;

    const eocd = JSON.parse(parse_eocd(tail));
    const cd = await src.slice(eocd.cd_offset, eocd.cd_size);
    if (token !== apkToken) return;

    const all = JSON.parse(parse_central_dir(cd, eocd.entry_count));
    const xxxNames = [];
    for (const entry of all) {
      const lower = entry.name.toLowerCase();
      const base = lower.slice(lower.lastIndexOf('/') + 1);
      apkEntriesByLowerPath.set(lower, entry);
      if (!apkEntriesByLowerBase.has(base)) apkEntriesByLowerBase.set(base, entry);
      if (lower.endsWith('.xxx')) {
        xxxNames.push(entry.name);
      } else if (lower.endsWith('.mp3')) {
        if (lower.startsWith('assets/music/') || !apkMp3s.has(base)) {
          apkMp3s.set(base, entry);
        }
      }
    }

    apkSource = src;

    const [itemsIni, bossIni, gameInt] = await Promise.all([
      readZipEntryBytes(src, findEntryBySuffix('cooked/sworditems.ini')),
      readZipEntryBytes(src, findEntryBySuffix('cooked/swordbossitems.ini')),
      readZipEntryBytes(src, findEntryBySuffix('localization/int/swordgame.int')),
    ]);
    if (token !== apkToken) return;

    if (game) {
      const catJson = game.load_game_data(
        itemsIni || new Uint8Array(0),
        bossIni || new Uint8Array(0),
        gameInt || new Uint8Array(0),
        xxxNames.join('\n'),
      );
      catalog = JSON.parse(catJson);
      const saved = localStorage.getItem(SAVE_KEY);
      campaign = JSON.parse(saved ? game.restore_save_str(saved) : game.get_campaign_json());
      if (catalog.bosses.length && !freeDuelBossVal) freeDuelBossVal = catalog.bosses[0].id;
      if (catalog.arenas.length && !freeDuelArenaVal) freeDuelArenaVal = catalog.arenas[0].id;
      syncMetaUi();
    }

    apkDropBar.classList.add('loaded');
    apkStatus.textContent = `${src.name} loaded · ${xxxNames.length} UE3 packages · ${catalog?.items?.length || 0} items · ${catalog?.bosses?.length || 0} bosses`;
    setLoading('');

    // Decode authentic Infinity Blade UI textures (T_Title, Shield, Super, Magic, Boss portraits) + live 3D Citadel background!
    await Promise.all([
      streamAuthenticUiArt(token),
      streamInitialScene(token),
    ]);
    if (desiredTrack) playTrack(desiredTrack);
  } catch (e) {
    if (token !== apkToken) return;
    setLoading('');
    apkStatus.textContent = 'Drop or select local infinity-blade-1-0-12.apk to load real UE3 assets';
    setError(errMsg(e));
  }
}

async function ensureHeroAssetsLoaded(myApk = apkToken) {
  if (!game || !apkSource || myApk !== apkToken) return;
  const animTask = (!heroAnimsLoaded && apkSource)
    ? (heroAnimsPromise ??= (async () => {
        const sg = findEntryByBase('swordgame.xxx');
        if (!sg) return;
        try {
          const bytes = await readZipEntryBytes(apkSource, sg);
          if (myApk === apkToken && bytes && game) {
            game.load_hero_anims(bytes);
            heroAnimsLoaded = true;
          }
        } catch {}
      })().finally(() => {
        if (myApk === apkToken && !heroAnimsLoaded) heroAnimsPromise = null;
      }))
    : Promise.resolve();
  await Promise.all([streamHeroEquipment(myApk), animTask]);
}

async function streamInitialScene(myApk) {
  if (!game || !apkSource || myApk !== apkToken) return;
  const plan = JSON.parse(game.start_citadel_fight());
  currentPlan = plan;
  await Promise.all([
    streamPackagesForFight(plan, myApk),
    ensureHeroAssetsLoaded(myApk),
  ]);
}

function cancelPrefetch() {
  ++prefetchToken;
  clearTimeout(prefetchTimer);
  prefetchTimer = 0;
}

function getNextStagePackages(plan) {
  if (!plan?.in_campaign || !catalog || !campaign) return [];
  const inVault = plan.route === 'vault';
  const encs = inVault ? (campaign.vault_encounters || []) : (campaign.citadel_encounters || []);
  const curIdx = inVault ? (campaign.vault_stage || 0) : (campaign.encounter_index || 0);
  const nextEnc = encs[curIdx + 1];
  if (!nextEnc) return [];
  const pkgs = [];
  const nextArena = catalog.arenas.find((a) => a.id === nextEnc.arena_id);
  const nextBoss = catalog.bosses.find((b) => b.id === nextEnc.boss_id);
  if (nextArena?.package && nextArena.package !== loadedArenaPkg) pkgs.push(nextArena.package);
  if (nextBoss?.package && nextBoss.package !== loadedBossPkg) pkgs.push(nextBoss.package);
  return pkgs;
}

function scheduleNextStagePrefetch(plan, myApk) {
  cancelPrefetch();
  if (!apkSource?.isRemote || myApk !== apkToken) return;
  const pkgs = getNextStagePackages(plan);
  if (!pkgs.length) return;
  const myPrefetch = prefetchToken;
  prefetchTimer = setTimeout(async () => {
    for (const pkgName of pkgs) {
      if (myPrefetch !== prefetchToken || myApk !== apkToken || !apkSource?.isRemote) return;
      const entry = findEntryByBase(pkgName);
      if (entry) await prefetchZipEntry(apkSource, entry);
    }
  }, 1200);
}

async function streamPackagesForFight(plan, myApk = apkToken) {
  if (!game || !apkSource || myApk !== apkToken) return false;
  cancelPrefetch();
  const myStream = ++streamToken;
  const isFresh = () => myApk === apkToken && myStream === streamToken;

  const arenaEntry = (plan.arena_package && plan.arena_package !== loadedArenaPkg)
    ? findEntryByBase(plan.arena_package)
    : null;
  const bossEntry = (plan.boss_package && plan.boss_package !== loadedBossPkg)
    ? findEntryByBase(plan.boss_package)
    : null;
  const slotTasks = [
    ['boss_weapon', plan.weapon_package],
    ['boss_shield', plan.shield_package],
  ].map(([slot, pkgName]) => {
    const entry = (pkgName && loadedSlots.get(slot) !== pkgName) ? findEntryByBase(pkgName) : null;
    const promise = entry ? readZipEntryBytes(apkSource, entry) : Promise.resolve(null);
    promise.catch(() => {});
    return { slot, pkgName, promise };
  });

  try {
    if (arenaEntry) {
      setLoading(`Entering ${plan.title || plan.arena_id}…`);
    } else if (bossEntry) {
      setLoading(`Summoning ${plan.boss_name || plan.boss_id}…`);
    }

    // Download arena + boss packages in parallel instead of serially
    const arenaPromise = arenaEntry ? readZipEntryBytes(apkSource, arenaEntry) : Promise.resolve(null);
    const bossPromise = bossEntry ? readZipEntryBytes(apkSource, bossEntry) : Promise.resolve(null);
    arenaPromise.catch(() => {});
    bossPromise.catch(() => {});

    if (arenaEntry) {
      const bytes = await arenaPromise;
      if (!isFresh()) return false;
      if (bytes) {
        await nextPaint();
        if (!isFresh()) return false;
        game.load_arena_package(plan.arena_id || plan.arena_package, bytes);
        loadedArenaPkg = plan.arena_package;
      }
    }

    if (bossEntry) {
      setLoading(`Summoning ${plan.boss_name || plan.boss_id}…`);
      const bytes = await bossPromise;
      if (!isFresh()) return false;
      if (bytes) {
        await nextPaint();
        if (!isFresh()) return false;
        game.load_boss_package(plan.boss_id || plan.boss_package, bytes);
        loadedBossPkg = plan.boss_package;
      }
    }

    for (const st of slotTasks) {
      if (!st.pkgName) {
        if (loadedSlots.get(st.slot)) {
          game.clear_equipment_slot(st.slot);
          loadedSlots.delete(st.slot);
        }
        continue;
      }
      if (loadedSlots.get(st.slot) !== st.pkgName) {
        const bytes = await st.promise;
        if (!isFresh()) return false;
        if (bytes) {
          game.load_equipment_package(st.slot, bytes);
          loadedSlots.set(st.slot, st.pkgName);
        }
      }
    }
    syncBossPortrait(plan.boss_id);
    if (isFresh()) scheduleNextStagePrefetch(plan, myApk);
    return isFresh();
  } finally {
    if (isFresh()) setLoading('');
  }
}

async function streamHeroEquipment(myApk = apkToken) {
  if (!game || !apkSource || !campaign || myApk !== apkToken) return;
  const ep = campaign.equipped_packages || {};
  const key = `${myApk}|${ep.armor || ''}|${ep.helmet || ''}|${ep.sword || ''}|${ep.shield || ''}`;
  if (heroEquipPromise && heroEquipKey === key) {
    return heroEquipPromise;
  }
  const myHeroStream = ++heroStreamToken;
  const isFresh = () => myApk === apkToken && myHeroStream === heroStreamToken;
  heroEquipKey = key;
  const task = (async () => {
    const items = [
      ['hero_armor', ep.armor],
      ['hero_helmet', ep.helmet],
      ['hero_sword', ep.sword],
      ['hero_shield', ep.shield],
    ]
      .filter(([slot, pkgName]) => pkgName && loadedSlots.get(slot) !== pkgName)
      .map(([slot, pkgName]) => {
        const entry = findEntryByBase(pkgName);
        const promise = entry ? readZipEntryBytes(apkSource, entry).catch(() => null) : Promise.resolve(null);
        return { slot, pkgName, promise };
      });
    for (const { slot, pkgName, promise } of items) {
      const bytes = await promise;
      if (!isFresh()) return;
      if (bytes) {
        try {
          game.load_equipment_package(slot, bytes);
          loadedSlots.set(slot, pkgName);
        } catch {}
      }
    }
  })().finally(() => {
    if (heroEquipPromise === task) {
      heroEquipPromise = null;
      heroEquipKey = '';
    }
  });
  heroEquipPromise = task;
  return task;
}

async function tryAutoLoadLocalApk() {
  try {
    const res = await fetch(AUTO_APK_URL, { method: 'HEAD' });
    const size = Number(res.headers.get('content-length') || 0);
    const acceptRanges = (res.headers.get('accept-ranges') || '').toLowerCase();
    if (res.ok && size > 22 && acceptRanges.includes('bytes')) {
      const src = makeRangeSource(AUTO_APK_URL, size, 'infinity-blade-1-0-12.apk');
      await indexApkSource(src);
      return;
    }
  } catch {}
  setError('Game assets not found on server (/data/infinity-blade-1-0-12.apk).');
}

// --- Phase & UI Synchronization ---

function saveCampaign() {
  if (!game) return;
  try {
    localStorage.setItem(SAVE_KEY, game.get_save_str());
  } catch {}
}

function setAppPhase(next) {
  appPhase = next;
  const cinematic = ['title', 'prologue', 'intro', 'result'].includes(next) && !drawerOpen;
  document.body.classList.toggle('cinematic', cinematic);
  document.body.classList.toggle('mode-explore', next === 'explore' && !drawerOpen);
  document.body.classList.toggle('armory-open', drawerOpen);

  titleScreen.hidden = drawerOpen || next !== 'title';
  storyLayer.hidden = drawerOpen || next !== 'prologue';
  bossIntroBanner.hidden = drawerOpen || next !== 'intro';
  exploreHud.hidden = drawerOpen || next !== 'explore';
  exploreTip.hidden = drawerOpen || next !== 'explore';
  combatHud.hidden = drawerOpen || next !== 'duel';
  controlsEl.hidden = drawerOpen || next !== 'duel';
  resultBanner.hidden = drawerOpen || next !== 'result';
  charDrawer.hidden = !drawerOpen;

  if (next !== 'duel' || drawerOpen) {
    releaseBlock();
    activeSlashStroke = [];
  }
  syncMetaUi();
}

function syncMetaUi() {
  if (!campaign) return;
  const blRoman = romanBloodline(campaign.bloodline);
  const inVault = campaign.route === 'vault';
  titleSub.textContent = inVault
    ? `Secret Vault · Bloodline ${blRoman} · ${campaign.encounter_title || 'Deathless Vault'}`
    : `Bloodline ${blRoman} · ${campaign.encounter_title || 'The Dark Citadel'}`;
  const seenPrologue = localStorage.getItem(PROLOGUE_SEEN_KEY) === '1';
  if (game) {
    btnBeginStory.disabled = false;
    btnBeginStory.textContent = inVault
      ? `Continue Secret Vault · Bloodline ${blRoman}`
      : seenPrologue
        ? `Enter Citadel · Bloodline ${blRoman}`
        : 'Begin The Bloodline';
  }
  exploreBloodline.textContent = `${inVault ? 'Secret Vault · ' : ''}Bloodline ${blRoman} · Lv.${campaign.level} · ${campaign.gold.toLocaleString()} Gold`;
  exploreStageName.textContent = `${campaign.encounter_title || 'Outer Citadel'} — ${campaign.next_boss || 'Titan'} Ahead`;
  if (campaign.vault_unlocked) {
    exploreVaultBtn.hidden = false;
    exploreVaultBtn.textContent = inVault ? 'Exit Vault' : 'Secret Vault';
  } else {
    exploreVaultBtn.hidden = true;
  }
  heroLvlLabel.textContent = `Siris · Lv.${campaign.level}`;

  drawerStrip.replaceChildren();
  for (const text of [
    `Bloodline ${blRoman}`,
    `Lv.${campaign.level}`,
    `${campaign.gold.toLocaleString()} G`,
    `${campaign.skill_points} SP`,
  ]) {
    const sp = document.createElement('span');
    sp.textContent = text;
    drawerStrip.appendChild(sp);
  }
  if (drawerOpen) renderDrawerBody();
}

// --- Unified Authentic Voiced Story & Branching Choice Engine ---

function cancelActiveStory() {
  ++storyToken;
  activeStorySkip = null;
  stopVoice();
  bloodlineCard.classList.remove('visible');
  storyChoicesEl.replaceChildren();
  storyChoicesEl.hidden = true;
  skipStoryBtn.hidden = false;
}

function renderStoryChoices(choices, myStory) {
  if (myStory !== storyToken) return;
  storyChoicesEl.replaceChildren();
  for (const ch of choices) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'story-choice-btn' + (ch.dark ? ' dark' : '');
    btn.textContent = ch.label;
    btn.addEventListener('click', () => {
      if (myStory !== storyToken) return;
      cancelActiveStory();
      ch.onSelect();
    });
    storyChoicesEl.appendChild(btn);
  }
  storyChoicesEl.hidden = false;
  skipStoryBtn.hidden = true;
  activeStorySkip = null;
}

function countEndings(mask) {
  const m = Number(mask) || 0;
  return (m & 1) + ((m >> 1) & 1) + ((m >> 2) & 1);
}

async function runStoryScene(beats, { cameraMode = 'prologue', music = null, choices = null, onComplete = null } = {}) {
  cancelActiveStory();
  const myStory = storyToken;
  unlockAudio();
  drawerOpen = false;
  setAppPhase('prologue');
  if (cameraMode) game?.set_camera_mode(cameraMode);
  if (music) playTrack(music);

  bloodlineCard.classList.remove('visible');
  storyChoicesEl.replaceChildren();
  storyChoicesEl.hidden = true;
  skipStoryBtn.hidden = false;
  subtitleSpeaker.textContent = '';
  subtitleText.textContent = '';

  const blRoman = romanBloodline(campaign?.bloodline || 1);
  let skippedToChoices = false;

  const finish = () => {
    if (myStory !== storyToken || skippedToChoices) return;
    if (choices && choices.length) {
      skippedToChoices = true;
      stopVoice();
      const last = beats[beats.length - 1];
      if (last) {
        subtitleSpeaker.textContent = (last.speaker || '').replace('{BL}', blRoman);
        subtitleText.textContent = (last.text || '').replace('{BL}', blRoman);
      }
      renderStoryChoices(choices, myStory);
      return;
    }
    cancelActiveStory();
    onComplete?.();
  };
  activeStorySkip = finish;

  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

  for (const beat of beats) {
    if (myStory !== storyToken || skippedToChoices) return;
    if (beat.card) {
      bloodlineCardEyebrow.textContent = (beat.eyebrow || '').replace('{BL}', blRoman);
      bloodlineCardTitle.textContent = (beat.title || '').replace('{BL}', blRoman);
      bloodlineCard.classList.add('visible');
    } else {
      bloodlineCard.classList.remove('visible');
    }
    subtitleSpeaker.textContent = (beat.speaker || '').replace('{BL}', blRoman);
    subtitleText.textContent = (beat.text || '').replace('{BL}', blRoman);
    if (beat.pkg && beat.wav) {
      playApkVoiceLine(beat.pkg, beat.wav, myStory);
    }
    await sleep(beat.dur || 4000);
    if (myStory !== storyToken || skippedToChoices) return;
  }

  finish();
}

function runPrologue() {
  ++navToken;
  ++streamToken;
  runStoryScene(PROLOGUE_BEATS, {
    cameraMode: 'prologue',
    music: TRACKS.menu,
    onComplete: () => {
      localStorage.setItem(PROLOGUE_SEEN_KEY, '1');
      enterCitadelExplore();
    },
  });
}

function skipPrologue() {
  if (activeStorySkip) {
    activeStorySkip();
  }
}

function runGodKingOfferChoice() {
  runStoryScene(GOD_KING_OFFER_BEATS, {
    cameraMode: 'prologue',
    music: 'Boss4A.mp3',
    choices: [
      {
        label: 'Refuse & Fight The God King',
        dark: false,
        onSelect: () => {
          runStoryScene(GOD_KING_REFUSE_BEATS, {
            cameraMode: 'prologue',
            music: 'Boss4A.mp3',
            onComplete: () => beginBossIntroSequence(false),
          });
        },
      },
      {
        label: 'Kneel & Join Me (Dark Ending)',
        dark: true,
        onSelect: () => {
          if (!game) return;
          try {
            campaign = JSON.parse(game.choose_kneel_ending());
          } catch (e) {
            setError(errMsg(e));
            return;
          }
          saveCampaign();
          syncMetaUi();
          runStoryScene(GOD_KING_KNEEL_BEATS, {
            cameraMode: 'victory',
            music: TRACKS.menu,
            onComplete: () => {
              const r = campaign?.last_reward;
              showResultScreen({
                mode: 'victory',
                title: 'Dark Ending · Champion of the Deathless',
                sub: `You swore fealty to The God King. Generations later, Bloodline ${romanBloodline(campaign.bloodline)} rises with new Titans awaiting in the Citadel.`,
                rewards: r
                  ? `+${r.gold} Gold · +${r.xp} XP${r.leveled_up ? ' · LEVEL UP (+2 SP)!' : ''} · ENDING ${countEndings(campaign.endings_mask)}/3 DISCOVERED`
                  : '',
                continueLabel: `Begin Bloodline ${romanBloodline(campaign.bloodline)}`,
                showVaultBtn: !!campaign?.vault_unlocked,
              });
            },
          });
        },
      },
    ],
  });
}

function showResultScreen({ mode, title, sub, rewards, continueLabel, showVaultBtn = false }) {
  resultBanner.dataset.mode = mode;
  resultTitle.textContent = title;
  resultSub.textContent = sub;
  resultRewards.textContent = rewards || '';
  btnResultContinue.textContent = continueLabel || 'Continue';
  btnResultVault.hidden = !showVaultBtn;
  setAppPhase('result');
}

// --- Authentic Citadel Exploration, Deathless Vault & Boss Buildup ---

async function enterCitadelExplore() {
  if (!game) return;
  const myNav = ++navToken;
  const myApk = apkToken;
  cancelActiveStory();
  unlockAudio();
  clearCallout();
  drawerOpen = false;
  vfxRings.length = 0;
  vfxFloats.length = 0;
  exploreVaultBtn.disabled = true;

  try {
    const plan = JSON.parse(game.start_citadel_fight());
    currentPlan = plan;
    campaign = JSON.parse(game.get_campaign_json());
    game.set_camera_mode('explore');
    setAppPhase('explore');
    ensureLoop();

    if (apkSource) {
      const [ok] = await Promise.all([
        streamPackagesForFight(plan, myApk),
        ensureHeroAssetsLoaded(myApk),
      ]);
      if (!ok || myNav !== navToken || myApk !== apkToken) return;
    }
    if (myNav !== navToken || myApk !== apkToken || drawerOpen || appPhase !== 'explore') return;
    syncMetaUi();
    playTrack(plan.route === 'vault' ? 'Boss3A.mp3' : TRACKS.menu);
  } finally {
    if (myNav === navToken) exploreVaultBtn.disabled = false;
  }
}

async function enterDeathlessVault() {
  if (!game) return;
  const myNav = ++navToken;
  const myApk = apkToken;
  cancelActiveStory();
  unlockAudio();
  clearCallout();
  drawerOpen = false;
  vfxRings.length = 0;
  vfxFloats.length = 0;
  exploreVaultBtn.disabled = true;

  try {
    const plan = JSON.parse(game.enter_deathless_vault());
    // On first descent (stage 0), auto-equip The Infinity Blade if owned so Siris carries it into the Vault!
    const snapCamp = JSON.parse(game.get_campaign_json());
    if (
      snapCamp.vault_stage === 0
      && (snapCamp.owned || []).includes('Sword_26')
      && snapCamp.equipped?.sword !== 'Sword_26'
    ) {
      try {
        game.equip_item('Sword_26');
      } catch {}
    }
    currentPlan = plan;
    campaign = JSON.parse(game.get_campaign_json());
    saveCampaign();
    game.set_camera_mode('explore');
    setAppPhase('explore');
    ensureLoop();

    if (apkSource) {
      const [ok] = await Promise.all([
        streamPackagesForFight(plan, myApk),
        ensureHeroAssetsLoaded(myApk),
      ]);
      if (!ok || myNav !== navToken || myApk !== apkToken) return;
    }
    if (myNav !== navToken || myApk !== apkToken || drawerOpen || appPhase !== 'explore') return;
    syncMetaUi();
    playTrack('Boss3A.mp3');
  } catch (e) {
    setError(errMsg(e));
  } finally {
    if (myNav === navToken) exploreVaultBtn.disabled = false;
  }
}

function beginBossIntroSequence(alreadyStartedInRust = false) {
  if (!game) return;
  unlockAudio();
  clearCallout();

  // Trigger authentic pre-battle story choices / Deathless Vault confrontations when approaching from Explore!
  if (alreadyStartedInRust && currentPlan?.in_campaign) {
    const bossLow = (currentPlan.boss_id || '').toLowerCase();
    if (currentPlan.route === 'citadel' && bossLow.includes('darklord')) {
      runGodKingOfferChoice();
      return;
    }
    if (currentPlan.route === 'vault' && Object.hasOwn(VAULT_INTRO_SCENES, bossLow)) {
      runStoryScene(VAULT_INTRO_SCENES[bossLow], {
        cameraMode: 'prologue',
        music: currentPlan.music || 'Boss3A.mp3',
        onComplete: () => beginBossIntroSequence(false),
      });
      return;
    }
  }

  if (!alreadyStartedInRust) {
    game.start_boss_intro();
  }
  setAppPhase('intro');

  const bossName = currentPlan?.boss_name || campaign?.next_boss || 'Citadel Guardian';
  const bossLvl = campaign?.next_boss_level || 1;
  introBossTitle.textContent = bossName;
  introBossSub.textContent = `Level ${bossLvl} · ${currentPlan?.title || 'Dark Citadel'}`;
  syncBossPortrait(currentPlan?.boss_id || campaign?.next_boss_id);

  // Play God King's opening taunt in Free Duel (Citadel already played Scene_4 + Scene_6!)
  if (!currentPlan?.in_campaign && (currentPlan?.boss_id || '').toLowerCase().includes('darklord')) {
    playApkVoiceLine('battle_6ft_godking_loc_int.xxx', 'GK_Sc2Ln1');
  }
  playTrack(currentPlan?.music || 'Boss1A.mp3');
}

async function launchFreeDuelFight(bossId, arenaId) {
  if (!game) return;
  const myNav = ++navToken;
  const myApk = apkToken;
  cancelActiveStory();
  unlockAudio();
  clearCallout();
  drawerOpen = false;
  const plan = JSON.parse(game.start_free_duel(bossId, arenaId));
  currentPlan = plan;
  game.set_camera_mode('title');
  setAppPhase('intro');
  ensureLoop();
  if (apkSource) {
    const [ok] = await Promise.all([
      streamPackagesForFight(plan, myApk),
      ensureHeroAssetsLoaded(myApk),
    ]);
    if (!ok || myNav !== navToken || myApk !== apkToken) return;
  }
  if (myNav !== navToken || myApk !== apkToken || drawerOpen) return;
  beginBossIntroSequence(false);
}

// --- Character / 3D Armory / Store / Citadel / Free Duel Drawer ---

async function openCharacterDrawer(defaultCat = activeDrawerCat) {
  if (!game || appPhase === 'prologue') return;
  ++navToken;
  cancelActiveStory();
  unlockAudio();
  if (!drawerOpen) {
    phaseBeforeDrawer = appPhase;
  }
  drawerOpen = true;
  activeDrawerCat = defaultCat;
  for (const c of catBtns) c.classList.toggle('active', c.dataset.cat === activeDrawerCat);
  game.set_view_mode('armory');
  campaign = JSON.parse(game.get_campaign_json());
  setAppPhase(appPhase);
  ensureLoop();
  const myApk = apkToken;
  await Promise.all([
    streamHeroEquipment(myApk),
    ensureItemIconsLoaded(myApk),
  ]);
  if (drawerOpen && myApk === apkToken) renderDrawerBody();
}

function closeCharacterDrawer() {
  if (!drawerOpen) return;
  drawerOpen = false;
  const resumePhase = phaseBeforeDrawer;
  if (game) {
    const camMap = {
      title: 'title',
      prologue: 'prologue',
      explore: 'explore',
      intro: 'intro',
      duel: 'duel',
      result: resultBanner.dataset.mode === 'victory' ? 'victory' : 'duel',
    };
    game.set_camera_mode(camMap[resumePhase] || 'explore');
  }
  setAppPhase(resumePhase);
}

function renderDrawerBody() {
  if (!catalog || !campaign) return;
  drawerBody.replaceChildren();

  if (activeDrawerCat === 'stats') {
    const stats = [
      { key: 'hp', name: 'Health', cur: `${Math.round(campaign.max_hp)} HP (+25 / SP)`, pts: campaign.stat_hp },
      { key: 'attack', name: 'Attack', cur: `${Math.round(campaign.attack)} ATK (+2 / SP)`, pts: campaign.stat_attack },
      { key: 'shield', name: 'Shield', cur: `${Math.round(campaign.shield_max)} Blocks (+1 / SP)`, pts: campaign.stat_shield },
      { key: 'magic', name: 'Magic', cur: `${Math.round(campaign.magic)} MAG (+2 / SP)`, pts: campaign.stat_magic },
    ];
    for (const st of stats) {
      const row = document.createElement('div');
      row.className = 'item-row';
      const info = document.createElement('div');
      info.className = 'item-info';
      const strong = document.createElement('strong');
      strong.textContent = `${st.name} (Rank ${st.pts})`;
      const span = document.createElement('span');
      span.textContent = st.cur;
      info.append(strong, span);
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'item-action';
      btn.textContent = '+1 SP';
      btn.disabled = campaign.skill_points <= 0;
      btn.addEventListener('click', () => {
        try {
          campaign = JSON.parse(game.spend_skill_point(st.key));
          saveCampaign();
          syncMetaUi();
        } catch (e) { setError(errMsg(e)); }
      });
      row.append(info, btn);
      drawerBody.appendChild(row);
    }
    return;
  }

  if (activeDrawerCat === 'citadel') {
    const mask = campaign.endings_mask || 0;
    const badgeWrap = document.createElement('div');
    badgeWrap.className = 'ending-badges';
    for (const [bit, label] of [
      [1, 'God King Slain'],
      [2, 'Dark Ending'],
      [4, 'True Ending'],
    ]) {
      const b = document.createElement('span');
      b.className = 'ending-badge' + ((mask & bit) ? ' earned' : '');
      b.textContent = (mask & bit) ? `✓ ${label}` : `○ ${label}`;
      badgeWrap.appendChild(b);
    }
    drawerBody.appendChild(badgeWrap);

    const inVault = campaign.route === 'vault';
    const encs = campaign.citadel_encounters || catalog.encounters || [];
    for (const enc of encs) {
      const boss = catalog.bosses.find((b) => b.id === enc.boss_id);
      const card = document.createElement('div');
      card.className = 'ladder-card'
        + (!inVault && enc.index === campaign.encounter_index ? ' current' : '')
        + (!inVault && enc.index < campaign.encounter_index ? ' done' : '');
      const st = document.createElement('strong');
      st.textContent = `${enc.index + 1}. ${enc.title}`;
      const sub = document.createElement('span');
      sub.textContent = boss ? boss.name : enc.boss_id;
      card.append(st, sub);
      drawerBody.appendChild(card);
    }
    const goBtn = document.createElement('button');
    goBtn.type = 'button';
    goBtn.className = 'ib-cta-btn';
    goBtn.style.marginTop = '8px';
    goBtn.textContent = inVault
      ? `Return to Citadel · Bloodline ${romanBloodline(campaign.bloodline)}`
      : `Enter Citadel · ${campaign.encounter_title || 'Stage'}`;
    goBtn.addEventListener('click', () => {
      if (inVault) {
        campaign = JSON.parse(game.return_to_citadel());
        saveCampaign();
      }
      enterCitadelExplore();
    });
    drawerBody.appendChild(goBtn);

    // Secret Underground Vault (Deathless Kings + Dark Lab True Ending)
    const vHead = document.createElement('div');
    vHead.className = 'vault-section-title';
    vHead.textContent = campaign.vault_unlocked
      ? 'Secret Underground Vault · Deathless Kings'
      : 'Secret Underground Vault (Defeat God King to Unlock)';
    drawerBody.appendChild(vHead);

    const vEncs = campaign.vault_encounters || [];
    for (const enc of vEncs) {
      const boss = catalog.bosses.find((b) => b.id === enc.boss_id);
      const card = document.createElement('div');
      card.className = 'ladder-card'
        + (inVault && enc.index === campaign.vault_stage ? ' current' : '')
        + (inVault && enc.index < campaign.vault_stage ? ' done' : '');
      const st = document.createElement('strong');
      st.textContent = `${enc.index + 1}. ${enc.title}`;
      const sub = document.createElement('span');
      sub.textContent = boss ? boss.name : enc.boss_id;
      card.append(st, sub);
      drawerBody.appendChild(card);
    }

    const vBtn = document.createElement('button');
    vBtn.type = 'button';
    vBtn.className = 'ib-cta-btn vault-cta';
    vBtn.style.marginTop = '8px';
    vBtn.disabled = !campaign.vault_unlocked;
    vBtn.textContent = campaign.vault_unlocked
      ? (inVault ? `Continue Vault · Stage ${campaign.vault_stage + 1}/4` : 'Descend into Secret Vault')
      : 'Locked · Claim The Infinity Blade';
    vBtn.addEventListener('click', () => enterDeathlessVault());
    drawerBody.appendChild(vBtn);
    return;
  }

  if (activeDrawerCat === 'free') {
    const bossLbl = document.createElement('label');
    bossLbl.className = 'field-label';
    bossLbl.textContent = 'Boss Opponent (30 APK Bosses)';
    const bossSel = document.createElement('select');
    for (const b of catalog.bosses) {
      const opt = document.createElement('option');
      opt.value = b.id;
      opt.textContent = `${b.name} (${b.archetype}, ${Math.round(b.hp)} HP)`;
      if (b.id === freeDuelBossVal) opt.selected = true;
      bossSel.appendChild(opt);
    }
    bossSel.addEventListener('change', () => { freeDuelBossVal = bossSel.value; });
    bossLbl.appendChild(bossSel);

    const arenaLbl = document.createElement('label');
    arenaLbl.className = 'field-label';
    arenaLbl.style.marginTop = '8px';
    arenaLbl.textContent = 'UE3 Citadel Arena';
    const arenaSel = document.createElement('select');
    for (const a of catalog.arenas) {
      const opt = document.createElement('option');
      opt.value = a.id;
      opt.textContent = a.name;
      if (a.id === freeDuelArenaVal) opt.selected = true;
      arenaSel.appendChild(opt);
    }
    arenaSel.addEventListener('change', () => { freeDuelArenaVal = arenaSel.value; });
    arenaLbl.appendChild(arenaSel);

    const launchBtn = document.createElement('button');
    launchBtn.type = 'button';
    launchBtn.className = 'ib-cta-btn';
    launchBtn.style.marginTop = '12px';
    launchBtn.textContent = 'Challenge Titan';
    launchBtn.addEventListener('click', () => {
      launchFreeDuelFight(bossSel.value, arenaSel.value);
    });
    drawerBody.append(bossLbl, arenaLbl, launchBtn);
    return;
  }

  // Equipment & Store list with REAL extracted B_ItemIcons_SF.xxx item icons!
  const ownedSet = new Set(campaign.owned || []);
  const eqId = campaign.equipped?.[activeDrawerCat] || '';
  const items = catalog.items
    .filter((i) => i.kind === activeDrawerCat)
    .sort((a, b) => a.cost - b.cost);

  for (const it of items) {
    const owned = ownedSet.has(it.id);
    const equipped = eqId === it.id;
    const xpCur = campaign.item_xp?.[it.id] || 0;
    const statParts = [];
    if (it.damage) statParts.push(`+${it.damage} ATK`);
    if (it.shield) statParts.push(`+${it.shield} SHD`);
    if (it.health) statParts.push(`+${it.health} HP`);
    if (it.magic) statParts.push(`+${it.magic} MAG`);
    if (it.element && it.element !== 'None') statParts.push(it.element);
    if (it.spell) statParts.push(it.spell);
    if (owned) statParts.push(xpCur >= it.xp ? 'MASTERED' : `XP ${xpCur}/${it.xp}`);

    const row = document.createElement('div');
    row.className = 'item-row' + (equipped ? ' equipped' : '');

    const iconUrl = getItemIconUrl(it);
    if (iconUrl) {
      const img = document.createElement('img');
      img.className = 'item-icon';
      img.src = iconUrl;
      img.alt = '';
      row.appendChild(img);
    }

    const info = document.createElement('div');
    info.className = 'item-info';
    const nameEl = document.createElement('strong');
    nameEl.textContent = it.name;
    const statsEl = document.createElement('span');
    statsEl.textContent = statParts.join(' · ') || 'Gear';
    info.append(nameEl, statsEl);
    row.appendChild(info);

    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'item-action' + (equipped ? ' equipped-tag' : '');
    if (equipped) {
      btn.textContent = 'Equipped';
      btn.disabled = true;
    } else if (owned) {
      btn.textContent = 'Equip';
      btn.addEventListener('click', async () => {
        try {
          campaign = JSON.parse(game.equip_item(it.id));
          saveCampaign();
          syncMetaUi();
          await streamHeroEquipment();
        } catch (e) { setError(errMsg(e)); }
      });
    } else {
      btn.textContent = `${it.cost.toLocaleString()} G`;
      btn.disabled = campaign.gold < it.cost;
      btn.addEventListener('click', async () => {
        try {
          campaign = JSON.parse(game.buy_item(it.id));
          campaign = JSON.parse(game.equip_item(it.id));
          saveCampaign();
          syncMetaUi();
          await streamHeroEquipment();
        } catch (e) { setError(errMsg(e)); }
      });
    }
    row.appendChild(btn);
    drawerBody.appendChild(row);
  }
}

// --- Rich 2D Combat & Exploration VFX Engine (Circles, Rings, Glints, Sparks, Curved Slash) ---

function spawnRing(x, y, r0, r1, color, lineWidth = 4, life = 0.42) {
  vfxRings.push({ x, y, r0, r1, color, lineWidth, life, maxLife: life });
}

function spawnSparks(x, y, count, color, speed = 340) {
  for (let i = 0; i < count; i++) {
    const ang = Math.random() * Math.PI * 2;
    const spd = speed * (0.35 + Math.random() * 0.9);
    vfxSparks.push({
      x,
      y,
      vx: Math.cos(ang) * spd,
      vy: Math.sin(ang) * spd - 60,
      life: 0.24 + Math.random() * 0.34,
      maxLife: 0.58,
      size: 1.5 + Math.random() * 2.5,
      color,
    });
  }
}

function spawnFloatText(x, y, text, color = '#ffebb6') {
  vfxFloats.push({ x, y, text, color, life: 1.15, maxLife: 1.15 });
}

function handleCombatVfxEvents(snap) {
  if (!Array.isArray(snap.events) || snap.events.length === 0) return;
  const cx = (snap.chest_uv?.[2] > 0.5 ? snap.chest_uv[0] : 0.5) * cssW;
  const cy = (snap.chest_uv?.[2] > 0.5 ? snap.chest_uv[1] : 0.48) * cssH;
  const wx = (snap.weapon_uv?.[2] > 0.5 ? snap.weapon_uv[0] : 0.5) * cssW;
  const wy = (snap.weapon_uv?.[2] > 0.5 ? snap.weapon_uv[1] : 0.44) * cssH;

  for (const ev of snap.events) {
    playSfx(ev);
    if (ev === 'PerfectParry' || ev === 'ClashWin' || ev === 'SuperCast') {
      spawnRing(wx, wy, 14, 155, 'rgba(255, 244, 188, 1)', 6, 0.44);
      spawnRing(wx, wy, 24, 215, 'rgba(255, 198, 82, 0.85)', 3.5, 0.54);
      spawnRing(wx, wy, 6, 90, 'rgba(255, 255, 255, 0.95)', 5, 0.26);
      spawnSparks(wx, wy, 36, '#ffe599', 480);
    } else if (ev === 'SwordClash') {
      spawnRing(cssW * 0.5, cssH * 0.46, 20, 180, 'rgba(255, 232, 148, 0.95)', 5, 0.45);
      spawnSparks(cssW * 0.5, cssH * 0.46, 28, '#fff4cc', 420);
    } else if (ev === 'Blocked' || ev === 'GuardClang') {
      spawnRing(wx, wy, 12, 95, 'rgba(140, 205, 255, 0.92)', 4, 0.32);
      spawnSparks(wx, wy, 16, '#a8dcff', 300);
    } else if (ev === 'Hit') {
      spawnRing(cx, cy, 10, 74, 'rgba(255, 224, 140, 0.8)', 3, 0.26);
      spawnSparks(cx, cy, 14, '#ffd984', 280);
    } else if (ev === 'MegaHit' || ev === 'UltraHit') {
      spawnRing(cx, cy, 18, 175, 'rgba(255, 206, 92, 0.95)', 5.5, 0.42);
      spawnRing(cx, cy, 8, 115, 'rgba(255, 255, 255, 0.95)', 4, 0.28);
      spawnSparks(cx, cy, 30, '#ffcf68', 440);
    } else if (ev === 'MagicCast') {
      spawnRing(cx, cy, 20, 220, 'rgba(114, 214, 255, 0.95)', 5, 0.52);
      spawnSparks(cx, cy, 28, '#9be8ff', 380);
    } else if (ev === 'ShieldBreak' || ev === 'PlayerHit') {
      spawnRing(cssW * 0.5, cssH * 0.62, 24, 210, 'rgba(255, 78, 92, 0.85)', 5, 0.42);
      spawnSparks(cssW * 0.5, cssH * 0.62, 22, '#ff6a74', 360);
    }
  }
}

function drawFourPointGlint(ctx, x, y, radius, angle, color) {
  ctx.save();
  ctx.translate(x, y);
  ctx.rotate(angle);
  ctx.fillStyle = color;
  for (let i = 0; i < 2; i++) {
    ctx.rotate(Math.PI / 2);
    ctx.beginPath();
    ctx.moveTo(0, -radius);
    ctx.quadraticCurveTo(radius * 0.14, -radius * 0.14, radius * 0.2, 0);
    ctx.quadraticCurveTo(radius * 0.14, radius * 0.14, 0, radius);
    ctx.quadraticCurveTo(-radius * 0.14, radius * 0.14, -radius * 0.2, 0);
    ctx.quadraticCurveTo(-radius * 0.14, -radius * 0.14, 0, -radius);
    ctx.fill();
  }
  ctx.restore();
}

function drawCurvedSwipeCue(ctx, x, y, r, kind, pulse) {
  ctx.save();
  ctx.translate(x, y);
  ctx.lineCap = 'round';
  ctx.strokeStyle = kind === 'unblockable'
    ? `rgba(255, 86, 98, ${0.85 * pulse})`
    : `rgba(255, 232, 152, ${0.92 * pulse})`;
  ctx.fillStyle = ctx.strokeStyle;
  ctx.lineWidth = 3.2;

  if (kind === 'unblockable') {
    // Pulsing double left/right dodge chevrons flanking the crimson warning circle
    for (const dir of [-1, 1]) {
      const ox = dir * (r + 18 + pulse * 6);
      ctx.beginPath();
      ctx.moveTo(ox - dir * 8, -11);
      ctx.lineTo(ox + dir * 4, 0);
      ctx.lineTo(ox - dir * 8, 11);
      ctx.stroke();
    }
  } else {
    // Bold directional swipe arrow pointing in the exact counter-parry direction (+X before rotation)
    let rot = 0;
    if (kind === 'parry_left') rot = Math.PI;
    else if (kind === 'parry_up') rot = -Math.PI / 2;
    else if (kind === 'parry_down') rot = Math.PI / 2;
    ctx.rotate(rot);
    const len = r + 14;
    const tip = len + 6;
    ctx.beginPath();
    ctx.moveTo(-len * 0.72, 2);
    ctx.quadraticCurveTo(0, -8, len, 0);
    ctx.stroke();
    // Crisp arrowhead pointing strictly along +X (the swipe direction)
    ctx.beginPath();
    ctx.moveTo(tip, 0);
    ctx.lineTo(len - 9, -8);
    ctx.lineTo(len - 5, 0);
    ctx.lineTo(len - 9, 8);
    ctx.closePath();
    ctx.fill();
  }
  ctx.restore();
}

function renderVfxOverlay(dt, nowSec, snap) {
  if (!vfxCtx) return;
  const ctx = vfxCtx;
  ctx.clearRect(0, 0, cssW, cssH);
  const uiScale = Math.min(1, Math.max(0.74, Math.min(cssW, cssH) / 500));

  // 1. Interactive 3D Exploration Hotspots (Authentic Glowing Infinity Blade Rings!)
  if (appPhase === 'explore' && !drawerOpen && snap?.hotspots?.length) {
    for (const hs of snap.hotspots) {
      if (hs.vis < 0.5) continue;
      const x = Math.max(36, Math.min(cssW - 36, hs.u * cssW));
      const y = Math.max(90, Math.min(cssH - 76, hs.v * cssH));
      const pulse = 0.5 + 0.5 * Math.sin(nowSec * 4.5 + x * 0.01);
      const isEngage = hs.kind === 'engage';
      const isGold = hs.kind === 'gold';
      const isPotion = hs.kind === 'potion';
      const col = isEngage
        ? [255, 206, 102]
        : isGold
          ? [255, 224, 118]
          : isPotion
            ? [86, 232, 152]
            : [110, 210, 255];
      const baseR = (isEngage ? 38 : isGold || isPotion ? 24 : 32) * uiScale;

      // Soft radial aura
      const grad = ctx.createRadialGradient(x, y, 2, x, y, baseR * 1.65);
      grad.addColorStop(0, `rgba(${col[0]}, ${col[1]}, ${col[2]}, ${0.34 + pulse * 0.16})`);
      grad.addColorStop(1, `rgba(${col[0]}, ${col[1]}, ${col[2]}, 0)`);
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(x, y, baseR * 1.65, 0, Math.PI * 2);
      ctx.fill();

      // Expanding outer beacon ring
      const outerR = baseR + ((nowSec * 0.85) % 1) * 26;
      const outerA = 1 - ((nowSec * 0.85) % 1);
      ctx.strokeStyle = `rgba(${col[0]}, ${col[1]}, ${col[2]}, ${outerA * 0.72})`;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.arc(x, y, outerR, 0, Math.PI * 2);
      ctx.stroke();

      // Crisp inner ring
      ctx.strokeStyle = `rgba(${col[0]}, ${col[1]}, ${col[2]}, 0.94)`;
      ctx.lineWidth = 2.6;
      ctx.beginPath();
      ctx.arc(x, y, baseR, 0, Math.PI * 2);
      ctx.stroke();

      // Rotating segmented halo
      ctx.save();
      ctx.translate(x, y);
      ctx.rotate(nowSec * (isEngage ? 0.9 : -0.7));
      ctx.strokeStyle = `rgba(255, 255, 255, 0.78)`;
      ctx.lineWidth = 1.6;
      for (let k = 0; k < 4; k++) {
        ctx.beginPath();
        ctx.arc(0, 0, baseR - 6, k * Math.PI / 2 + 0.25, k * Math.PI / 2 + 0.95);
        ctx.stroke();
      }
      ctx.restore();

      // Center icon + label
      ctx.fillStyle = '#fff9ea';
      ctx.font = `700 ${isEngage ? 18 : 14}px Georgia, serif`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(isEngage ? '⚔' : isGold ? '◈' : isPotion ? '✚' : '◎', x, y);

      ctx.font = '700 10px system-ui, sans-serif';
      ctx.fillStyle = `rgba(${col[0]}, ${col[1]}, ${col[2]}, 0.98)`;
      ctx.shadowColor = 'rgba(0,0,0,0.95)';
      ctx.shadowBlur = 8;
      const lbl = isEngage ? 'ENGAGE TITAN' : isGold ? 'GOLD BAG' : isPotion ? 'POTION' : 'ADVANCE';
      ctx.fillText(lbl, x, y + baseR + 15);
      ctx.shadowBlur = 0;
    }
  }

  // 2. Authentic Circular Parry Alert, Weapon Glint, Clash Ring & Stagger Target Circles in Duel!
  if (appPhase === 'duel' && !drawerOpen && snap && snap.outcome === 'Ongoing') {
    const rawWx = (snap.weapon_uv?.[2] > 0.5 ? snap.weapon_uv[0] : 0.5) * cssW;
    const rawWy = (snap.weapon_uv?.[2] > 0.5 ? snap.weapon_uv[1] : 0.44) * cssH;
    const wx = Math.max(52, Math.min(cssW - 52, rawWx));
    const wy = Math.max(115, Math.min(cssH - 132, rawWy));
    const cx = Math.max(52, Math.min(cssW - 52, (snap.chest_uv?.[2] > 0.5 ? snap.chest_uv[0] : 0.5) * cssW));
    const cy = Math.max(115, Math.min(cssH - 132, (snap.chest_uv?.[2] > 0.5 ? snap.chest_uv[1] : 0.48) * cssH));

    if (snap.boss_state === 'Telegraph' || snap.boss_state === 'Strike') {
      const isStrike = snap.boss_state === 'Strike';
      const isUnblock = snap.attack_kind === 'unblockable';
      const pulse = 0.72 + 0.28 * Math.sin(nowSec * 22);
      const innerR = (isUnblock ? 34 : 30) * uiScale;
      // Contracting timing ring shrinks smoothly onto innerR right as Strike/Parry window opens!
      const prog = isStrike ? 1.0 : (snap.telegraph_t || 0);
      const outerR = innerR + (1.0 - prog) * 62 * uiScale;
      const col = isUnblock ? [255, 68, 82] : [255, 214, 108];

      // Weapon glint flare right on the swinging blade!
      const glintR = (isStrike ? 38 * pulse : 16 + prog * 18) * uiScale;
      drawFourPointGlint(ctx, wx, wy, glintR, nowSec * 3.5, isUnblock ? 'rgba(255,140,148,0.92)' : 'rgba(255,248,210,0.95)');

      // Soft glow behind ring
      const grad = ctx.createRadialGradient(wx, wy, 4, wx, wy, innerR * 1.9);
      grad.addColorStop(0, `rgba(${col[0]},${col[1]},${col[2]},${isStrike ? 0.36 : 0.16})`);
      grad.addColorStop(1, `rgba(${col[0]},${col[1]},${col[2]},0)`);
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(wx, wy, innerR * 1.9, 0, Math.PI * 2);
      ctx.fill();

      // Contracting timing outer circle
      if (!isStrike) {
        ctx.strokeStyle = `rgba(${col[0]},${col[1]},${col[2]},${0.38 + prog * 0.55})`;
        ctx.lineWidth = 2.4;
        ctx.beginPath();
        ctx.arc(wx, wy, outerR, 0, Math.PI * 2);
        ctx.stroke();
      }

      // Target inner parry / dodge circle
      ctx.strokeStyle = isStrike
        ? `rgba(255, 250, 224, 0.98)`
        : `rgba(${col[0]},${col[1]},${col[2]},0.72)`;
      ctx.lineWidth = isStrike ? 4.0 : 2.2;
      ctx.beginPath();
      ctx.arc(wx, wy, innerR, 0, Math.PI * 2);
      ctx.stroke();

      // Rotating runic dashed halo during active parry window
      if (isStrike) {
        ctx.save();
        ctx.translate(wx, wy);
        ctx.rotate(nowSec * 5.0);
        ctx.strokeStyle = `rgba(${col[0]},${col[1]},${col[2]},0.95)`;
        ctx.lineWidth = 2.6;
        for (let k = 0; k < 6; k++) {
          ctx.beginPath();
          ctx.arc(0, 0, innerR + 7, k * Math.PI / 3 + 0.15, k * Math.PI / 3 + 0.72);
          ctx.stroke();
        }
        ctx.restore();
      }

      // Directional swipe/dodge chevron + compact cue text
      drawCurvedSwipeCue(ctx, wx, wy, innerR, snap.attack_kind, pulse);
      if (snap.hint) {
        ctx.font = '700 11px system-ui, sans-serif';
        ctx.textAlign = 'center';
        ctx.fillStyle = isUnblock ? '#ffd0d4' : '#fff3c4';
        ctx.shadowColor = 'rgba(0,0,0,0.95)';
        ctx.shadowBlur = 8;
        ctx.fillText(snap.hint, wx, wy + innerR + 28);
        ctx.shadowBlur = 0;
      }
    } else if (snap.boss_state === 'Clash') {
      // Sword Clash rapid-tap circular gauge dead center!
      const mx = cssW * 0.5;
      const my = cssH * 0.48;
      const meter = Math.max(0, Math.min(1, snap.clash_meter ?? 0.5));
      const pulse = 1 + 0.08 * Math.sin(nowSec * 28);
      const r = 64 * uiScale * pulse;

      if (Math.random() < 0.65) {
        spawnSparks(mx + (Math.random() - 0.5) * 30, my + (Math.random() - 0.5) * 20, 3, '#ffe79c', 360);
      }

      ctx.fillStyle = 'rgba(18, 14, 8, 0.55)';
      ctx.beginPath();
      ctx.arc(mx, my, r, 0, Math.PI * 2);
      ctx.fill();

      ctx.strokeStyle = 'rgba(255, 224, 130, 0.35)';
      ctx.lineWidth = 8;
      ctx.beginPath();
      ctx.arc(mx, my, r, 0, Math.PI * 2);
      ctx.stroke();

      ctx.strokeStyle = '#ffeb9e';
      ctx.lineWidth = 8;
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.arc(mx, my, r, -Math.PI / 2, -Math.PI / 2 + Math.PI * 2 * meter);
      ctx.stroke();

      ctx.fillStyle = '#fff9e6';
      ctx.font = '700 14px Georgia, serif';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText('TAP FAST!', mx, my);
    } else if (snap.boss_state === 'Staggered') {
      // Authentic Infinity Blade pulsing golden Break Target Circles + `!` pips on staggered Titan!
      const frac = Math.max(0, Math.min(1, snap.stagger_t || 0));
      const pulse = 0.78 + 0.22 * Math.sin(nowSec * 12);
      const r = 46 * uiScale * (0.92 + 0.1 * pulse);
      ctx.strokeStyle = `rgba(255, 226, 132, ${0.42 + 0.4 * frac})`;
      ctx.lineWidth = 2.2;
      ctx.beginPath();
      ctx.arc(cx, cy, r + 12, 0, Math.PI * 2);
      ctx.stroke();

      ctx.strokeStyle = `rgba(255, 240, 180, ${0.88 * pulse})`;
      ctx.lineWidth = 3.2;
      ctx.beginPath();
      ctx.arc(cx, cy, r, -Math.PI / 2, -Math.PI / 2 + Math.PI * 2 * frac);
      ctx.stroke();

      // Break exclamation pips (`! ! !`) showing remaining counter window
      const pips = Math.max(1, Math.ceil(frac * 3));
      ctx.fillStyle = '#ffebb6';
      ctx.font = '700 18px Georgia, serif';
      ctx.textAlign = 'center';
      ctx.shadowColor = 'rgba(0,0,0,0.95)';
      ctx.shadowBlur = 10;
      ctx.fillText('! '.repeat(pips).trim(), cx, cy - r - 18);
      ctx.font = '700 11px system-ui, sans-serif';
      ctx.fillText(snap.combo >= 2 ? `SLASH! ×${snap.combo}` : 'SWIPE TO SLASH!', cx, cy + r + 20);
      ctx.shadowBlur = 0;
    }
  }

  // 3. Expanding Shockwave Rings (Parry, Clash, Block, Magic, Mega/Ultra)
  for (let i = vfxRings.length - 1; i >= 0; i--) {
    const rg = vfxRings[i];
    rg.life -= dt;
    if (rg.life <= 0) { vfxRings.splice(i, 1); continue; }
    const u = 1 - rg.life / rg.maxLife;
    const ease = 1 - Math.pow(1 - u, 3);
    const r = rg.r0 + (rg.r1 - rg.r0) * ease;
    ctx.save();
    ctx.globalAlpha = Math.max(0, 1 - u);
    ctx.strokeStyle = rg.color;
    ctx.lineWidth = Math.max(1, rg.lineWidth * (1 - u * 0.7));
    ctx.beginPath();
    ctx.arc(rg.x, rg.y, r, 0, Math.PI * 2);
    ctx.stroke();
    ctx.restore();
  }

  // 4. Ballistic Steel & Gold Sparks with Velocity Tails
  for (let i = vfxSparks.length - 1; i >= 0; i--) {
    const sp = vfxSparks[i];
    sp.life -= dt;
    if (sp.life <= 0) { vfxSparks.splice(i, 1); continue; }
    const px = sp.x, py = sp.y;
    sp.vy += 680 * dt;
    sp.x += sp.vx * dt;
    sp.y += sp.vy * dt;
    const a = Math.max(0, sp.life / sp.maxLife);
    ctx.save();
    ctx.globalAlpha = a;
    ctx.strokeStyle = sp.color;
    ctx.lineWidth = sp.size;
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.moveTo(px, py);
    ctx.lineTo(sp.x, sp.y);
    ctx.stroke();
    ctx.restore();
  }

  // 5. Curved Tapered Glowing Blade Slash Trail (live drag + fading independent strokes)
  for (let i = slashStrokes.length - 1; i >= 0; i--) {
    slashStrokes[i].life -= dt;
    if (slashStrokes[i].life <= 0) slashStrokes.splice(i, 1);
  }
  const drawBladeCurve = (pts, baseAlpha) => {
    if (pts.length < 2) return;
    ctx.save();
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    for (let i = 1; i < pts.length; i++) {
      const p0 = pts[i - 1];
      const p1 = pts[i];
      const t = i / (pts.length - 1);
      const taper = Math.sin(t * Math.PI);
      // Outer golden glow
      ctx.strokeStyle = `rgba(255, 206, 98, ${baseAlpha * 0.55})`;
      ctx.lineWidth = 3 + taper * 14;
      ctx.beginPath();
      ctx.moveTo(p0.x, p0.y);
      ctx.lineTo(p1.x, p1.y);
      ctx.stroke();
      // Hot incandescent blade core
      ctx.strokeStyle = `rgba(255, 252, 236, ${baseAlpha * 0.96})`;
      ctx.lineWidth = 1.5 + taper * 5;
      ctx.beginPath();
      ctx.moveTo(p0.x, p0.y);
      ctx.lineTo(p1.x, p1.y);
      ctx.stroke();
    }
    ctx.restore();
  };
  for (const st of slashStrokes) {
    drawBladeCurve(st.pts, Math.max(0, st.life / st.maxLife));
  }
  drawBladeCurve(activeSlashStroke, 0.9);

  // 6. Floating Pickup / Status Texts
  for (let i = vfxFloats.length - 1; i >= 0; i--) {
    const fl = vfxFloats[i];
    fl.life -= dt;
    if (fl.life <= 0) { vfxFloats.splice(i, 1); continue; }
    fl.y -= 36 * dt;
    const a = Math.max(0, fl.life / fl.maxLife);
    ctx.save();
    ctx.globalAlpha = a;
    ctx.font = '700 15px Georgia, serif';
    ctx.textAlign = 'center';
    ctx.fillStyle = fl.color;
    ctx.shadowColor = 'rgba(0,0,0,0.95)';
    ctx.shadowBlur = 10;
    ctx.fillText(fl.text, fl.x, fl.y);
    ctx.restore();
  }
}

// --- Combat Controls ---

function setBlockUi(active, broken = false) {
  btnBlock.classList.toggle('active', active);
  btnBlock.classList.toggle('broken', broken);
  btnBlock.setAttribute('aria-pressed', String(active));
  if (uiArt.shieldNormal) {
    shieldBtnImg.src = broken
      ? (uiArt.shieldBroken || uiArt.shieldNormal)
      : active
        ? (uiArt.shieldBlocking || uiArt.shieldNormal)
        : uiArt.shieldNormal;
  }
}

function syncBlock(forceRelease = false) {
  const inDuel = appPhase === 'duel' && !drawerOpen;
  const active = inDuel && (blockPointerId !== null || blockKeys.size > 0);
  if (active) {
    if (!blockingSent) { blockingSent = true; game?.set_block(true); }
  } else if (blockingSent || forceRelease) {
    blockingSent = false; game?.set_block(false);
  }
  setBlockUi(active, !!lastSnap?.shield_broken);
}

function releaseBlock() {
  const had = blockPointerId !== null || blockKeys.size > 0 || blockingSent;
  blockPointerId = null;
  blockKeys.clear();
  syncBlock(had);
}

function flashBtn(btn) {
  btn.classList.add('flash');
  setTimeout(() => btn.classList.remove('flash'), 140);
}

function triggerDodge(dir) {
  if (appPhase !== 'duel' || drawerOpen || !game) return;
  releaseBlock();
  game.on_dodge(dir);
  flashBtn(dir < 0 ? btnDodgeLeft : btnDodgeRight);
}

function clearCallout() {
  prevSnapCallout = '';
  calloutUntil = 0;
  calloutVisible = false;
  calloutEl.textContent = '';
  calloutEl.classList.remove('visible');
}

function calloutTone(text) {
  const up = text.toUpperCase();
  if (up.includes('SHIELD BREAK') || up.includes('DEFEAT') || up.includes('WRONG ANGLE') || up.includes('DODGE ONLY')) return 'crimson';
  if (up.includes('MAGIC') || up.includes('HEAL') || up.includes('AEGIS')) return 'magic';
  if (up.includes('DODGE BREAK') || up.includes('BLOCK BREAK')) return 'gold';
  if (up.includes('BLOCK') || up.includes('DODGE') || up.includes('CLANG') || up.includes('TOO EARLY')) return 'steel';
  return 'gold';
}

function applySnapshot(snap, now) {
  lastSnap = snap;

  // Sync camera-driven automatic transitions from Rust (Explore pan -> BossIntro -> Duel!)
  if (!drawerOpen) {
    if (appPhase === 'explore' && snap.camera_mode === 'intro') {
      beginBossIntroSequence(true);
    } else if (appPhase === 'intro' && snap.camera_mode === 'duel') {
      setAppPhase('duel');
    }
  }

  bossNameEl.textContent = snap.boss;
  bossHpFill.style.width = `${clampPct(snap.boss_hp, snap.boss_max_hp)}%`;
  bossHpText.textContent = `Lv.${snap.boss_level} · ${Math.max(0, Math.ceil(snap.boss_hp))} / ${Math.round(snap.boss_max_hp)}`;

  const playerPct = clampPct(snap.player_hp, snap.player_max_hp);
  playerHpFill.style.width = `${playerPct}%`;
  playerHpFill.classList.toggle('low', playerPct <= 30);
  playerHpText.textContent = `${Math.max(0, Math.ceil(snap.player_hp))} / ${Math.round(snap.player_max_hp)}`;

  shieldFill.style.width = `${clampPct(snap.shield, snap.shield_max)}%`;
  shieldFill.classList.toggle('broken', !!snap.shield_broken);
  if (shieldLabelEl) {
    shieldLabelEl.textContent = snap.shield_broken
      ? 'BROKEN'
      : `${Math.max(0, Math.ceil(snap.shield))} / ${Math.round(snap.shield_max)}`;
  }

  const supPct = Math.min(100, snap.super_charge || 0);
  superFullImg.style.clipPath = `inset(${100 - supPct}% 0 0 0)`;
  btnSuper.classList.toggle('ready', supPct >= 100);

  const magPct = Math.min(100, snap.magic_charge || 0);
  magicFullImg.style.clipPath = `inset(${100 - magPct}% 0 0 0)`;
  btnMagic.classList.toggle('ready', magPct >= 100);
  magicLabel.textContent = snap.spell || 'MAGIC';

  const inDuel = appPhase === 'duel' && !drawerOpen;
  const isBlocking = inDuel && !!snap.blocking;
  setBlockUi(isBlocking, !!snap.shield_broken);
  if (inDuel) blockingSent = isBlocking;

  if (inDuel && snap.callout) {
    if (snap.callout !== prevSnapCallout || !calloutVisible) {
      calloutEl.textContent = snap.callout;
      calloutEl.dataset.tone = calloutTone(snap.callout);
      calloutEl.classList.add('visible');
      calloutVisible = true;
      calloutUntil = now + 820;
    }
    prevSnapCallout = snap.callout;
  } else {
    prevSnapCallout = '';
    if (calloutVisible && (!inDuel || now >= calloutUntil)) {
      calloutEl.classList.remove('visible');
      calloutVisible = false;
    }
  }

  handleCombatVfxEvents(snap);

  if (inDuel && snap.outcome === 'Victory') {
    saveCampaign();
    campaign = JSON.parse(game.get_campaign_json());
    const r = snap.reward;
    const wasCampaign = !!currentPlan?.in_campaign;
    const bossLow = (snap.boss_id || '').toLowerCase();
    const blRoman = romanBloodline(campaign.bloodline);
    const rewardText = r
      ? `+${r.gold} Gold · +${r.xp} XP${r.leveled_up ? ' · LEVEL UP (+2 SP)!' : ''}${r.unlocked_infinity_blade ? ' · THE INFINITY BLADE CLAIMED!' : ''}`
      : '';
    playTrack(TRACKS.victory);

    if (wasCampaign && r?.true_ending_completed) {
      runStoryScene(TRUE_ENDING_BEATS, {
        cameraMode: 'victory',
        onComplete: () => {
          showResultScreen({
            mode: 'victory',
            title: 'True Ending · The Deathless Broken',
            sub: `You vanquished ${snap.boss} in The Dark Lab and broke the Secret Vault! Bloodline ${blRoman} awaits with freshly rotated Titans.`,
            rewards: `${rewardText} · +2 BONUS SP · ENDING ${countEndings(campaign.endings_mask)}/3 UNLOCKED`,
            continueLabel: `Begin Bloodline ${blRoman}`,
            showVaultBtn: true,
          });
        },
      });
    } else if (wasCampaign && bossLow.includes('darklord')) {
      runStoryScene(GOD_KING_VICTORY_BEATS, {
        cameraMode: 'victory',
        onComplete: () => {
          showResultScreen({
            mode: 'victory',
            title: 'The God King Vanquished',
            sub: r?.unlocked_infinity_blade
              ? 'You claimed The Infinity Blade and broke the seal beneath the Citadel! Descend into the Secret Underground Vault to face the Deathless Kings — or ascend to the next Bloodline.'
              : `The God King has fallen! Descend into the Secret Underground Vault to challenge the Deathless Kings, or continue to Bloodline ${blRoman}.`,
            rewards: rewardText,
            continueLabel: `Begin Bloodline ${blRoman} (New Titans)`,
            showVaultBtn: !!campaign?.vault_unlocked,
          });
        },
      });
    } else {
      const inVault = wasCampaign && campaign.route === 'vault';
      const returnLabel = campaign.route === 'vault' ? 'Return to Secret Vault' : 'Return to Citadel';
      showResultScreen({
        mode: 'victory',
        title: inVault ? 'Deathless Guardian Vanquished' : 'Victory',
        sub: `${snap.boss} vanquished!`,
        rewards: rewardText,
        continueLabel: !wasCampaign
          ? returnLabel
          : inVault
            ? `Advance Deeper into Vault (${campaign.vault_stage + 1}/4)`
            : 'Continue into Citadel',
        showVaultBtn: false,
      });
    }
  } else if (inDuel && snap.outcome === 'Defeat') {
    saveCampaign();
    campaign = JSON.parse(game.get_campaign_json());
    const wasCampaign = !!currentPlan?.in_campaign;
    const bossLow = (snap.boss_id || '').toLowerCase();
    const blRoman = romanBloodline(campaign.bloodline);
    playTrack(TRACKS.defeat);

    const showDefeat = () => {
      const returnLabel = campaign.route === 'vault' ? 'Return to Secret Vault' : 'Return to Citadel';
      showResultScreen({
        mode: 'defeat',
        title: 'Fallen in Battle',
        sub: wasCampaign
          ? `Felled by ${snap.boss}. 20 years later, your descendant rises to begin Bloodline ${blRoman}.`
          : `Felled by ${snap.boss} in Free Duel.`,
        rewards: '',
        continueLabel: wasCampaign ? `Begin Bloodline ${blRoman}` : returnLabel,
        showVaultBtn: !!campaign?.vault_unlocked && campaign.route !== 'vault',
      });
    };

    if (wasCampaign && bossLow.includes('darklord')) {
      runStoryScene(GOD_KING_DEFEAT_BEATS, {
        cameraMode: 'prologue',
        onComplete: showDefeat,
      });
    } else {
      showDefeat();
      playApkVoiceLine('birthright_p_loc_int.xxx', 'KN_Sc2aLn1-01');
    }
  }
}

// --- Main Loop ---

function ensureLoop() {
  if (rafRunning || !game) return;
  rafRunning = true;
  lastFrameTime = 0;
  requestAnimationFrame(frame);
}

function frame(now) {
  if (!game) { rafRunning = false; return; }
  if (document.hidden) { lastFrameTime = 0; requestAnimationFrame(frame); return; }
  const dt = lastFrameTime ? Math.min(0.05, Math.max(0, (now - lastFrameTime) / 1000)) : 0.016;
  lastFrameTime = now;

  try {
    const active = appPhase === 'duel' && !drawerOpen;
    const raw = game.step_and_render(dt, active);
    const snap = JSON.parse(raw);
    if (!drawerOpen) applySnapshot(snap, now);
    renderVfxOverlay(dt, now / 1000, snap);
  } catch (e) {
    rafRunning = false;
    lastFrameTime = 0;
    setError(`Render error: ${errMsg(e)}`);
    return;
  }
  requestAnimationFrame(frame);
}

// --- Explore Hotspot Hit-Testing ---

function tryTapExploreHotspot(x, y) {
  if (!lastSnap?.hotspots?.length || !game) return false;
  let best = null;
  let bestDist = 56;
  for (const hs of lastSnap.hotspots) {
    if (hs.vis < 0.5) continue;
    const hx = Math.max(36, Math.min(cssW - 36, hs.u * cssW));
    const hy = Math.max(90, Math.min(cssH - 76, hs.v * cssH));
    const d = Math.hypot(x - hx, y - hy);
    if (d < bestDist) {
      bestDist = d;
      best = { ...hs, hx, hy };
    }
  }
  if (!best) return false;

  if (best.kind === 'waypoint' || best.kind === 'engage') {
    spawnRing(best.hx, best.hy, 24, 120, 'rgba(128, 220, 255, 0.95)', 4, 0.42);
    playSfx('Waypoint');
    if (best.kind === 'engage') {
      game.advance_explore_step();
    } else {
      game.advance_explore_step();
    }
    return true;
  }
  if (best.kind === 'gold') {
    const amt = 65 + (campaign?.bloodline || 1) * 35 + (campaign?.encounter_index || 0) * 20;
    campaign = JSON.parse(game.collect_explore_gold(amt));
    saveCampaign();
    syncMetaUi();
    spawnRing(best.hx, best.hy, 14, 96, 'rgba(255, 226, 118, 0.95)', 4, 0.4);
    spawnSparks(best.hx, best.hy, 22, '#ffe078', 280);
    spawnFloatText(best.hx, best.hy - 12, `+${amt} GOLD`, '#ffe694');
    playSfx('PickupGold');
    return true;
  }
  if (best.kind === 'potion') {
    if (game.collect_explore_potion()) {
      spawnRing(best.hx, best.hy, 14, 96, 'rgba(86, 232, 152, 0.95)', 4, 0.4);
      spawnSparks(best.hx, best.hy, 20, '#72f0ab', 260);
      spawnFloatText(best.hx, best.hy - 12, 'HEALTH RESTORED', '#98ffca');
      playSfx('PickupPotion');
    }
    return true;
  }
  return false;
}

// --- Pointer & Keyboard Input ---

canvas.addEventListener('pointerdown', (e) => {
  if (e.pointerType === 'mouse' && e.button !== 0) return;
  unlockAudio();
  if (appPhase === 'duel' && !drawerOpen && lastSnap?.boss_state === 'Clash') {
    game?.on_clash_tap();
    spawnRing(e.clientX, e.clientY, 12, 85, 'rgba(255, 240, 175, 0.9)', 3.5, 0.25);
    spawnSparks(e.clientX, e.clientY, 10, '#ffe89c', 320);
    return;
  }
  if (pointerId !== null) return;
  pointerId = e.pointerId;
  ptrStartX = ptrLastX = e.clientX;
  ptrStartY = ptrLastY = e.clientY;
  ptrMovedSq = 0;
  try { canvas.setPointerCapture?.(e.pointerId); } catch {}

  if (appPhase === 'duel' && !drawerOpen) {
    activeSlashStroke = [{ x: e.clientX, y: e.clientY }];
  }
});

canvas.addEventListener('pointermove', (e) => {
  if (e.pointerId !== pointerId) return;
  const dx = e.clientX - ptrLastX;
  const dy = e.clientY - ptrLastY;
  ptrLastX = e.clientX;
  ptrLastY = e.clientY;
  const totalDx = e.clientX - ptrStartX;
  const totalDy = e.clientY - ptrStartY;
  ptrMovedSq = Math.max(ptrMovedSq, totalDx * totalDx + totalDy * totalDy);

  if (drawerOpen) {
    game?.rotate_armory(dx * 0.012);
    return;
  }
  if (appPhase === 'explore') {
    game?.add_look_delta(-dx * 0.0028, -dy * 0.0022);
    return;
  }
  if (appPhase === 'duel' && activeSlashStroke.length) {
    activeSlashStroke.push({ x: e.clientX, y: e.clientY });
    if (activeSlashStroke.length > 22) activeSlashStroke.shift();
    if (Math.random() < 0.45 && ptrMovedSq > 64) {
      spawnSparks(e.clientX, e.clientY, 1, '#ffe69e', 110);
    }
  }
});

const finishPointer = (e) => {
  if (e.pointerId !== pointerId) return;
  const dx = e.clientX - ptrStartX;
  const dy = e.clientY - ptrStartY;
  pointerId = null;
  try { canvas.releasePointerCapture?.(e.pointerId); } catch {}

  if (drawerOpen) return;

  if (appPhase === 'explore') {
    if (ptrMovedSq < 18 * 18) {
      tryTapExploreHotspot(e.clientX, e.clientY);
    }
    return;
  }

  if (appPhase === 'duel' && game) {
    if (dx * dx + dy * dy >= SWIPE_MIN_SQ) {
      game.on_swipe(dx, dy);
      if (activeSlashStroke.length >= 2) {
        slashStrokes.push({ pts: activeSlashStroke.slice(), life: 0.25, maxLife: 0.25 });
        if (slashStrokes.length > 6) slashStrokes.shift();
      }
      spawnSparks(e.clientX, e.clientY, 6, '#fff2c2', 200);
    }
    activeSlashStroke = [];
  }
};

canvas.addEventListener('pointerup', finishPointer);
canvas.addEventListener('pointercancel', () => { pointerId = null; activeSlashStroke = []; });
window.addEventListener('pointerup', finishPointer);

btnDodgeLeft.addEventListener('pointerdown', (e) => { e.preventDefault(); unlockAudio(); triggerDodge(-1); });
btnDodgeRight.addEventListener('pointerdown', (e) => { e.preventDefault(); unlockAudio(); triggerDodge(1); });
btnBlock.addEventListener('pointerdown', (e) => {
  if (appPhase !== 'duel' || drawerOpen) return;
  e.preventDefault();
  unlockAudio();
  blockPointerId = e.pointerId;
  try { btnBlock.setPointerCapture?.(e.pointerId); } catch {}
  syncBlock();
});
const releaseBlockPtr = (e) => {
  if (blockPointerId !== null && e.pointerId === blockPointerId) {
    blockPointerId = null;
    syncBlock(true);
  }
};
for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
  btnBlock.addEventListener(ev, releaseBlockPtr);
}
window.addEventListener('pointerup', releaseBlockPtr);

btnSuper.addEventListener('click', () => { unlockAudio(); if (appPhase === 'duel' && !drawerOpen) game?.trigger_super(); });
btnMagic.addEventListener('click', () => { unlockAudio(); if (appPhase === 'duel' && !drawerOpen) game?.cast_magic(); });

window.addEventListener('keydown', (e) => {
  const tag = e.target?.tagName;
  if (tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA') return;
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  if (e.code === 'Escape' && !e.repeat) {
    if (drawerOpen) { closeCharacterDrawer(); return; }
    if (appPhase === 'prologue') {
      if (activeStorySkip) skipPrologue();
      return;
    }
    if (appPhase === 'duel' || appPhase === 'explore') { openCharacterDrawer(); return; }
  }
  if (appPhase === 'explore' && !drawerOpen && (e.code === 'Space' || e.code === 'Enter') && !e.repeat) {
    e.preventDefault();
    unlockAudio();
    game?.advance_explore_step();
    return;
  }
  if (appPhase !== 'duel' || drawerOpen) return;
  switch (e.code) {
    case 'KeyA':
    case 'ArrowLeft':
      if (!e.repeat) { e.preventDefault(); unlockAudio(); triggerDodge(-1); }
      break;
    case 'KeyD':
    case 'ArrowRight':
      if (!e.repeat) { e.preventDefault(); unlockAudio(); triggerDodge(1); }
      break;
    case 'KeyS':
    case 'Space':
      e.preventDefault();
      if (lastSnap?.boss_state === 'Clash') {
        if (!e.repeat) { unlockAudio(); game?.on_clash_tap(); }
        return;
      }
      if (!e.repeat) { unlockAudio(); blockKeys.add(e.code); syncBlock(); }
      break;
    case 'KeyQ':
      if (!e.repeat) { e.preventDefault(); unlockAudio(); game?.trigger_super(); }
      break;
    case 'KeyE':
      if (!e.repeat) { e.preventDefault(); unlockAudio(); game?.cast_magic(); }
      break;
  }
});
window.addEventListener('keyup', (e) => { if (blockKeys.delete(e.code)) syncBlock(true); });
window.addEventListener('blur', () => { releaseBlock(); pointerId = null; activeSlashStroke = []; });

// --- Button Wiring ---

btnBeginStory.addEventListener('click', () => {
  unlockAudio();
  const seen = localStorage.getItem(PROLOGUE_SEEN_KEY) === '1';
  if (seen) enterCitadelExplore();
  else runPrologue();
});
btnTitlePrologue.addEventListener('click', () => runPrologue());
btnTitleChar.addEventListener('click', () => openCharacterDrawer('sword'));
skipStoryBtn.addEventListener('click', () => skipPrologue());

exploreVaultBtn.addEventListener('click', () => {
  if (!game || !campaign?.vault_unlocked) return;
  if (campaign.route === 'vault') {
    campaign = JSON.parse(game.return_to_citadel());
    saveCampaign();
    enterCitadelExplore();
  } else {
    enterDeathlessVault();
  }
});
exploreCharBtn.addEventListener('click', () => openCharacterDrawer('sword'));
exploreTitleBtn.addEventListener('click', () => {
  ++navToken;
  ++streamToken;
  cancelActiveStory();
  game?.set_camera_mode('title');
  setAppPhase('title');
  playTrack(TRACKS.menu);
});
combatCharBtn.addEventListener('click', () => openCharacterDrawer('sword'));
closeDrawerBtn.addEventListener('click', () => closeCharacterDrawer());

btnResultVault.addEventListener('click', () => enterDeathlessVault());
btnResultContinue.addEventListener('click', () => enterCitadelExplore());
btnResultChar.addEventListener('click', () => openCharacterDrawer('sword'));

for (const btn of [btnTitleMute, exploreMuteBtn, combatMuteBtn]) {
  btn.addEventListener('click', () => { unlockAudio(); setMuted(!muted); });
}

for (const b of catBtns) {
  b.addEventListener('click', () => {
    activeDrawerCat = b.dataset.cat;
    for (const c of catBtns) c.classList.toggle('active', c === b);
    renderDrawerBody();
  });
}

apkInput.addEventListener('change', () => {
  const file = apkInput.files?.[0];
  if (file) indexApkSource(makeFileSource(file));
  apkInput.value = '';
});
apkDropBar.addEventListener('dragover', (e) => { e.preventDefault(); apkDropBar.classList.add('drag-over'); });
apkDropBar.addEventListener('dragleave', () => apkDropBar.classList.remove('drag-over'));
apkDropBar.addEventListener('drop', (e) => {
  e.preventDefault();
  apkDropBar.classList.remove('drag-over');
  const file = e.dataTransfer?.files?.[0];
  if (file) indexApkSource(makeFileSource(file));
});

window.addEventListener('resize', () => syncCanvasSize(true));
window.addEventListener('orientationchange', () => setTimeout(() => syncCanvasSize(true), 120));
window.visualViewport?.addEventListener('resize', () => syncCanvasSize(true));

// --- Boot ---

async function boot() {
  try {
    syncCanvasSize(false);
    await ensureWasm();
    game = await GameRuntime.create(canvas);
    game.set_mobile_quality(IS_MOBILE);
    backendPill.textContent = `Renderer: ${game.backend_name()}${IS_MOBILE ? ' · Mobile' : ''}`;
    syncCanvasSize(true);

    const saved = localStorage.getItem(SAVE_KEY);
    campaign = JSON.parse(saved ? game.restore_save_str(saved) : game.get_campaign_json());
    catalog = JSON.parse(game.load_game_data(new Uint8Array(0), new Uint8Array(0), new Uint8Array(0), ''));
    if (catalog.bosses.length) freeDuelBossVal = catalog.bosses[0].id;
    if (catalog.arenas.length) freeDuelArenaVal = catalog.arenas[0].id;
    game.set_camera_mode('title');
    setAppPhase('title');
    ensureLoop();

    await tryAutoLoadLocalApk();
  } catch (e) {
    backendPill.textContent = 'GPU Error';
    setError(`Initialization failed: ${errMsg(e)}`);
  }
}

boot();
