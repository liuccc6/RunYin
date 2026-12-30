(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = (s) => document.querySelector(s);
  const $$ = (s) => Array.from(document.querySelectorAll(s));

  const state = {
    tracks: [],
    trackMap: new Map(),
    userData: {
      music_dirs: [],
      favorites: [],
      playlists: [],
      recent: [],
      settings: {
        volume: 0.85,
        play_mode: 'order',
        last_track_id: '',
        close_behavior: 'ask',
        output_device: '',
        global_shortcuts: true,
        auto_organize_downloads: true,
        rename_on_organize: true,
        theme: 'dark',
        lyrics_theme: 'coral',
        lyrics_played_color: '#ff4d5a',
        lyrics_unplayed_color: '#f1f5f9',
        lyrics_karaoke: true,
        download_dir: '',
      },
    },
    selectedTrackId: null,
    sites: [],
    downloads: [],
    activeDownloads: new Map(),
    devices: [],
    activeDevice: '',
    view: 'all',
    subFilter: null,
    search: '',
    sortBy: 'artist',
    queue: [],
    queueIndex: -1,
    currentTrack: null,
    playing: false,
    muted: false,
    currentTime: 0,
    duration: 0,
    anchorAudioTime: 0,
    anchorPerfMs: performance.now(),
    lyrics: [],
    lyricsOffsetMs: 0,
    activeLyricIdx: -1,
    activeLineStart: 0,
    activeLineEnd: 0,
    karaokeCharEls: [],
    manualScrollUntil: 0,
    desktopLyricsOpen: false,
    desktopLyricsLocked: false,
    lastPushedDeskKey: '',
    lastDeskSyncMs: 0,
    lrcModalTrackId: null,
    editingSiteId: null,
    editingTrack: null,
    editingCoverBase64: null,
    coverBust: new Map(),
  };

  let toastTimer = null;
  let draggingSeek = false;

  function coverUrl(id, thumb = false) {
    const bust = state.coverBust.get(id);
    return `http://cover.localhost/${id}${thumb ? '_sm' : ''}${bust ? `?v=${bust}` : ''}`;
  }

  function toast(msg) {
    const el = $('#toast');
    el.textContent = msg;
    el.classList.remove('hidden');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add('hidden'), 2600);
  }

  function fmtTime(sec) {
    if (!isFinite(sec) || sec < 0) return '00:00';
    const m = Math.floor(sec / 60);
    const s = Math.floor(sec % 60);
    return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  }

  function fmtBytes(bytes) {
    if (!isFinite(bytes) || bytes <= 0) return '0 MB';
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
    if (bytes >= 1024 * 1024 * 1024) return `${(bytes / 1073741824).toFixed(2)} GB`;
    return `${(bytes / 1048576).toFixed(1)} MB`;
  }

  function fmtSizeMb(mb) {
    if (!isFinite(mb) || mb <= 0) return '—';
    return mb >= 100 ? `${mb.toFixed(0)} MB` : `${mb.toFixed(1)} MB`;
  }

  function parentDirOf(p) {
    if (!p) return '';
    const idx = Math.max(p.lastIndexOf('\\'), p.lastIndexOf('/'));
    return idx > 0 ? p.slice(0, idx) : p;
  }

  function escapeHtml(s) {
    return String(s || '').replace(/[&<>"']/g, m => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[m]));
  }

  const APP_THEMES = [
    { id: 'dark', name: '暗夜曜石', dot: '#181b26', accent: '#ff4d5a' },
    { id: 'light', name: '纯白简约', dot: '#ffffff', accent: '#e53946' },
    { id: 'ocean', name: '深海幽蓝', dot: '#0c192a', accent: '#38bdf8' },
    { id: 'forest', name: '森语翠绿', dot: '#0f1d17', accent: '#10b981' },
    { id: 'amber', name: '暖茶鎏金', dot: '#251d17', accent: '#f59e0b' },
    { id: 'sakura', name: '樱雾浅粉', dot: '#fce7f3', accent: '#ec4899' },
  ];

  const LYRIC_THEMES = [
    { id: 'coral', name: '珊瑚流光', unplayed: '#f1f5f9', played: '#ff4d5a' },
    { id: 'sky', name: '晴空电音', unplayed: '#e2e8f0', played: '#38bdf8' },
    { id: 'emerald', name: '翡翠清韵', unplayed: '#e6f4ee', played: '#10b981' },
    { id: 'gold', name: '黑胶鎏金', unplayed: '#f5ecd7', played: '#fbbf24' },
    { id: 'sakura', name: '樱花甜粉', unplayed: '#fff1f2', played: '#f472b6' },
    { id: 'cyber', name: '霓虹紫青', unplayed: '#a5f3fc', played: '#c084fc' },
  ];

  function applyLyricsStyle() {
    const s = state.userData.settings || {};
    const played = s.lyrics_played_color || '#ff4d5a';
    const unplayed = s.lyrics_unplayed_color || '#f1f5f9';
    const karaoke = s.lyrics_karaoke !== false;
    document.documentElement.style.setProperty('--lrc-played', played);
    document.documentElement.style.setProperty('--lrc-unplayed', unplayed);

    const pIn = $('#set-lrc-played');
    const uIn = $('#set-lrc-unplayed');
    const kIn = $('#set-lrc-karaoke');
    const pHex = $('#set-lrc-played-hex');
    const uHex = $('#set-lrc-unplayed-hex');
    const prev = $('#lrc-preview-karaoke');
    if (pIn) pIn.value = played;
    if (uIn) uIn.value = unplayed;
    if (pHex) pHex.textContent = played;
    if (uHex) uHex.textContent = unplayed;
    if (kIn) kIn.checked = karaoke;
    if (prev) prev.classList.toggle('static-mode', !karaoke);
  }

  async function saveLyricsStyle(theme, playedColor, unplayedColor, karaoke) {
    state.userData.settings.lyrics_theme = theme;
    state.userData.settings.lyrics_played_color = playedColor;
    state.userData.settings.lyrics_unplayed_color = unplayedColor;
    state.userData.settings.lyrics_karaoke = karaoke;
    applyLyricsStyle();
    renderThemeSwatches();
    await invoke('set_lyrics_style', { theme, playedColor, unplayedColor, karaoke });
    if (state.activeLyricIdx >= 0) {
      rebuildActiveKaraokeLine(state.activeLyricIdx);
      updateFullscreenKaraoke();
    }
    pushDesktopLyricsNow(true);
  }

  function applyAppTheme(themeId) {
    const valid = APP_THEMES.some(t => t.id === themeId) ? themeId : 'dark';
    document.documentElement.setAttribute('data-theme', valid);
    renderThemeSwatches();
  }

  function renderThemeSwatches() {
    const cur = state.userData.settings?.theme || 'dark';
    for (const sel of ['#theme-swatch-grid', '#settings-theme-grid']) {
      const box = $(sel);
      if (!box) continue;
      box.innerHTML = '';
      for (const th of APP_THEMES) {
        const btn = document.createElement('button');
        btn.className = 'theme-swatch' + (th.id === cur ? ' active' : '');
        btn.innerHTML = `<span class="swatch-dot" style="background:linear-gradient(135deg,${th.dot} 48%,${th.accent} 52%)"></span><span>${th.name}</span>`;
        btn.addEventListener('click', async (e) => {
          e.stopPropagation();
          applyAppTheme(th.id);
          await persistSettings({ theme: th.id });
          toast(`🎨 已切换主题：${th.name}`);
          $('#theme-popover').classList.add('hidden');
        });
        box.appendChild(btn);
      }
    }
    const lrcBox = $('#settings-lrc-theme-group');
    if (lrcBox) {
      const curLrc = state.userData.settings?.lyrics_theme || 'coral';
      lrcBox.innerHTML = '';
      for (const lt of LYRIC_THEMES) {
        const btn = document.createElement('button');
        btn.className = 'theme-swatch' + (lt.id === curLrc ? ' active' : '');
        btn.innerHTML = `<span class="swatch-dot" style="background:linear-gradient(90deg,${lt.played} 50%,${lt.unplayed} 50%)"></span><span>${lt.name}</span>`;
        btn.addEventListener('click', async () => {
          const karaoke = state.userData.settings?.lyrics_karaoke !== false;
          await saveLyricsStyle(lt.id, lt.played, lt.unplayed, karaoke);
          toast(`✨ 歌词双色预设已切换：${lt.name}`);
        });
        lrcBox.appendChild(btn);
      }
    }
  }

  async function loadLibrary(rescan = false) {
    const data = await invoke('get_library', { rescan });
    state.tracks = data.tracks || [];
    state.trackMap = new Map(state.tracks.map(t => [t.id, t]));
    state.userData = data.user_data || state.userData;
    state.sites = data.sites || [];
    state.downloads = data.downloads || [];
    state.devices = data.devices || [];
    state.activeDevice = data.active_device || '';

    applyAppTheme(state.userData.settings?.theme || 'dark');
    applyLyricsStyle();
    const vol = state.userData.settings?.volume ?? 0.85;
    $('#vol-slider').value = vol;
    updateModeButton();
    renderSidebarBadges();
    renderPlaylistNav();
    renderCurrentView();

    const lastId = state.userData.settings?.last_track_id;
    if (!state.currentTrack && lastId && state.trackMap.has(lastId)) {
      const tr = state.trackMap.get(lastId);
      state.queue = getVisibleTracks();
      state.queueIndex = Math.max(0, state.queue.findIndex(x => x.id === lastId));
      await loadTrack(tr, false);
    }
  }

  function renderSidebarBadges() {
    $('#badge-all').textContent = state.tracks.length;
    $('#badge-fav').textContent = (state.userData.favorites || []).filter(id => state.trackMap.has(id)).length;
    $('#badge-recent').textContent = (state.userData.recent || []).filter(id => state.trackMap.has(id)).length;
  }

  function renderPlaylistNav() {
    const wrap = $('#playlist-nav-list');
    wrap.innerHTML = '';
    for (const pl of (state.userData.playlists || [])) {
      const btn = document.createElement('button');
      btn.className = 'nav-item' + (state.view === `playlist:${pl.id}` ? ' active' : '');
      const cnt = (pl.trackIds || []).filter(id => state.trackMap.has(id)).length;
      btn.innerHTML = `
        <span class="nav-icon">▤</span>
        <span class="nav-text">${escapeHtml(pl.name)}</span>
        <span class="nav-badge">${cnt}</span>
        <span class="pl-del-btn" title="删除歌单">✕</span>
      `;
      btn.addEventListener('click', (e) => {
        if (e.target.classList.contains('pl-del-btn')) {
          e.stopPropagation();
          if (confirm(`确定删除歌单「${pl.name}」吗？（不会删除本地音频文件）`)) {
            managePlaylist({ action: 'delete', id: pl.id });
          }
          return;
        }
        switchView(`playlist:${pl.id}`);
      });
      wrap.appendChild(btn);
    }
  }

  function switchView(view, subFilter = null) {
    state.view = view;
    state.subFilter = subFilter;
    $$('.sidebar .nav-item').forEach(b => b.classList.remove('active'));
    const matchBtn = $(`.sidebar .nav-item[data-view="${view}"]`);
    if (matchBtn) matchBtn.classList.add('active');
    else renderPlaylistNav();
    renderCurrentView();
    $('#content-scroll').scrollTop = 0;
  }

  function getVisibleTracks() {
    let list = [];
    if (state.subFilter) {
      if (state.subFilter.type === 'artist') list = state.tracks.filter(t => t.artist === state.subFilter.value);
      else if (state.subFilter.type === 'album') list = state.tracks.filter(t => t.album === state.subFilter.value);
    } else if (state.view === 'all') {
      list = [...state.tracks];
    } else if (state.view === 'favorites') {
      list = (state.userData.favorites || []).map(id => state.trackMap.get(id)).filter(Boolean);
    } else if (state.view === 'recent') {
      list = (state.userData.recent || []).map(id => state.trackMap.get(id)).filter(Boolean);
    } else if (state.view.startsWith('playlist:')) {
      const pid = state.view.slice(9);
      const pl = (state.userData.playlists || []).find(x => x.id === pid);
      list = pl ? (pl.trackIds || []).map(id => state.trackMap.get(id)).filter(Boolean) : [];
    }

    const q = state.search.trim().toLowerCase();
    if (q) {
      list = list.filter(t =>
        t.title.toLowerCase().includes(q) ||
        t.artist.toLowerCase().includes(q) ||
        t.album.toLowerCase().includes(q) ||
        t.codec.toLowerCase().includes(q)
      );
    }

    if (state.view !== 'recent' || q) {
      const by = state.sortBy;
      list.sort((a, b) => {
        if (by === 'title') return a.title.localeCompare(b.title, 'zh-CN');
        if (by === 'album') return a.album.localeCompare(b.album, 'zh-CN') || a.title.localeCompare(b.title, 'zh-CN');
        if (by === 'duration') return b.duration - a.duration;
        if (by === 'size') return (b.size_mb || 0) - (a.size_mb || 0);
        if (by === 'codec') return a.codec.localeCompare(b.codec) || a.artist.localeCompare(b.artist, 'zh-CN');
        if (by === 'mtime') return b.mtime - a.mtime;
        return a.artist.localeCompare(b.artist, 'zh-CN') || a.title.localeCompare(b.title, 'zh-CN');
      });
    }
    return list;
  }

  function renderCurrentView() {
    $('#view-tracks').classList.add('hidden');
    $('#view-grid').classList.add('hidden');
    $('#view-sites').classList.add('hidden');
    $('#view-organizer').classList.add('hidden');
    $('#view-settings').classList.add('hidden');
    $('#btn-back-subview').classList.toggle('hidden', !state.subFilter);

    if (state.view === 'sites') {
      $('#view-title').textContent = '外站找歌 / 下载';
      $('#view-subtitle').textContent = '独立净化窗口 · 广告拦截 · 下载完成自动入库配精准歌词';
      $('#view-actions').classList.add('hidden');
      $('#view-sites').classList.remove('hidden');
      renderSitesView();
      return;
    }

    if (state.view === 'organizer') {
      $('#view-title').textContent = '新歌一键整理';
      $('#view-subtitle').textContent = '纯 Rust 并发清洗标签 · 补齐封面 · 毫秒时长精准配词';
      $('#view-actions').classList.add('hidden');
      $('#view-organizer').classList.remove('hidden');
      renderOrganizerStats();
      return;
    }

    if (state.view === 'settings') {
      $('#view-title').textContent = '设置与声卡';
      $('#view-subtitle').textContent = `当前输出设备：${state.activeDevice || '系统默认 WASAPI 设备'}`;
      $('#view-actions').classList.add('hidden');
      $('#view-settings').classList.remove('hidden');
      renderSettingsView();
      return;
    }

    if ((state.view === 'artists' || state.view === 'albums') && !state.subFilter) {
      $('#view-actions').classList.add('hidden');
      $('#view-grid').classList.remove('hidden');
      renderCardGrid(state.view);
      return;
    }

    $('#view-actions').classList.remove('hidden');
    $('#view-tracks').classList.remove('hidden');

    const tracks = getVisibleTracks();
    if (state.subFilter) {
      $('#view-title').textContent = state.subFilter.value;
      $('#view-subtitle').textContent = `${state.subFilter.type === 'artist' ? '歌手全部作品' : '专辑曲目'} · 共 ${tracks.length} 首`;
    } else if (state.view === 'all') {
      $('#view-title').textContent = '全部音乐';
      const lossless = tracks.filter(t => t.codec !== 'MP3').length;
      $('#view-subtitle').textContent = `共 ${tracks.length} 首 · ${lossless} 首无损音频 · Rust WASAPI 直通输出`;
    } else if (state.view === 'favorites') {
      $('#view-title').textContent = '我喜欢的音乐';
      $('#view-subtitle').textContent = `共 ${tracks.length} 首红心收藏`;
    } else if (state.view === 'recent') {
      $('#view-title').textContent = '最近播放';
      $('#view-subtitle').textContent = `最近聆听 ${tracks.length} 首`;
    } else if (state.view.startsWith('playlist:')) {
      const pid = state.view.slice(9);
      const pl = (state.userData.playlists || []).find(x => x.id === pid);
      $('#view-title').textContent = pl ? pl.name : '歌单';
      $('#view-subtitle').textContent = `自建歌单 · 共 ${tracks.length} 首`;
    }

    renderTrackRows(tracks);
  }

  function renderTrackRows(tracks) {
    const container = $('#track-rows');
    const frag = document.createDocumentFragment();
    const favSet = new Set(state.userData.favorites || []);
    const curId = state.currentTrack?.id;

    if (!tracks.length) {
      if (state.view === 'all' && !state.search.trim() && !state.subFilter) {
        container.innerHTML = `
          <div class="empty-library-box">
            <h3>🎵 欢迎使用润音 RunYin · 本地无损音乐播放器</h3>
            <p>还没有扫描到本地音乐。点击下方按钮选择你存放无损音频（FLAC / WAV / APE / DTS / DSD / MP3）的文件夹，立即开启原汁原味的 WASAPI 听歌体验。</p>
            <button id="btn-empty-pick-dir" class="primary-btn">📁 选择本地音乐文件夹</button>
          </div>
        `;
        const pickBtn = $('#btn-empty-pick-dir');
        if (pickBtn) {
          pickBtn.addEventListener('click', async () => {
            const chosen = await invoke('pick_folder', { initialDir: state.userData.music_dirs?.[0] || '' });
            if (chosen) {
              await invoke('update_music_dirs', { dirs: [chosen] });
              await loadLibrary(false);
              toast(`✓ 已加载音乐库：共 ${state.tracks.length} 首歌曲`);
            }
          });
        }
      } else {
        container.innerHTML = `<div style="padding:56px;text-align:center;color:var(--text-3)">这里还没有匹配的歌曲</div>`;
      }
      return;
    }

    tracks.forEach((tr, idx) => {
      const row = document.createElement('div');
      const isCur = tr.id === curId;
      const isFav = favSet.has(tr.id);
      row.className = 'track-row' + (isCur ? ' playing' : '') + (tr.id === state.selectedTrackId ? ' selected' : '');

      const idxHtml = isCur
        ? `<span class="eq-bars ${!state.playing ? 'paused' : ''}"><i></i><i></i><i></i></span>`
        : String(idx + 1).padStart(2, '0');

      const codecTitle = tr.codec === 'DTS' ? 'DTS 多声道无损环绕（FFmpeg 智能解码 + 防削波输出）' : tr.codec;
      row.innerHTML = `
        <div class="col-idx" data-act="play" title="点击立即播放">${idxHtml}</div>
        <div class="tr-title-cell">
          <div class="tr-thumb-wrap" data-act="play" title="点击立即播放">
            <img class="tr-thumb" loading="lazy" src="${coverUrl(tr.id, true)}" onerror="this.style.visibility='hidden'" />
            <div class="tr-thumb-play">▶</div>
          </div>
          <div class="tr-title-meta">
            <div class="tr-title-line">
              <span class="tr-title">${escapeHtml(tr.title)}</span>
              <span class="tag-codec tag-${tr.codec}" title="${codecTitle}">${tr.codec}</span>
              ${tr.has_lrc ? '<span class="tag-lrc" title="已有本地精准歌词">词</span>' : ''}
            </div>
          </div>
        </div>
        <div class="tr-artist" title="${escapeHtml(tr.artist)}">${escapeHtml(tr.artist)}</div>
        <div class="tr-album" title="${escapeHtml(tr.album)}">${escapeHtml(tr.album)}</div>
        <div class="tr-actions">
          <button class="row-icon-btn ${isFav ? 'liked' : ''}" data-act="fav" title="红心收藏">${isFav ? '♥' : '♡'}</button>
          <button class="row-icon-btn" data-act="more" title="更多操作">⋯</button>
        </div>
        <div class="col-size">${fmtSizeMb(tr.size_mb)}</div>
        <div class="col-dur">${fmtTime(tr.duration)}</div>
      `;

      row.addEventListener('dblclick', () => playFromList(tracks, idx));
      row.addEventListener('click', (e) => {
        const actBtn = e.target.closest('[data-act]');
        if (actBtn) {
          e.stopPropagation();
          if (actBtn.dataset.act === 'play') playFromList(tracks, idx);
          else if (actBtn.dataset.act === 'fav') toggleFavorite(tr.id);
          else showContextMenu(e.clientX, e.clientY, tr, tracks);
          return;
        }
        state.selectedTrackId = tr.id;
        $$('.track-row.selected').forEach(r => r.classList.remove('selected'));
        row.classList.add('selected');
      });
      row.addEventListener('contextmenu', (e) => {
        e.preventDefault();
        showContextMenu(e.clientX, e.clientY, tr, tracks);
      });
      frag.appendChild(row);
    });

    container.innerHTML = '';
    container.appendChild(frag);
  }

  function renderCardGrid(type) {
    const q = state.search.trim().toLowerCase();
    const map = new Map();
    for (const t of state.tracks) {
      const key = type === 'artists' ? t.artist : t.album;
      if (q && !key.toLowerCase().includes(q)) continue;
      if (!map.has(key)) map.set(key, { name: key, tracks: [], coverId: t.id, sub: t.artist });
      map.get(key).tracks.push(t);
    }
    const groups = Array.from(map.values()).sort((a, b) => b.tracks.length - a.tracks.length || a.name.localeCompare(b.name, 'zh-CN'));
    $('#view-title').textContent = type === 'artists' ? '按歌手浏览' : '按专辑浏览';
    $('#view-subtitle').textContent = `共 ${groups.length} ${type === 'artists' ? '位歌手' : '张专辑'}`;

    const grid = $('#view-grid');
    const frag = document.createDocumentFragment();
    for (const g of groups) {
      const card = document.createElement('div');
      card.className = 'media-card' + (type === 'artists' ? ' artist-card' : '');
      card.innerHTML = `
        <img loading="lazy" src="${coverUrl(g.coverId, false)}" />
        <div class="card-name" title="${escapeHtml(g.name)}">${escapeHtml(g.name)}</div>
        <div class="card-sub">${type === 'artists' ? `${g.tracks.length} 首歌曲` : `${escapeHtml(g.sub)} · ${g.tracks.length} 首`}</div>
      `;
      card.addEventListener('click', () => {
        switchView(type, { type: type === 'artists' ? 'artist' : 'album', value: g.name });
      });
      frag.appendChild(card);
    }
    grid.innerHTML = '';
    grid.appendChild(frag);
  }

  // ===== External Sites & Downloads View =====
  function renderActiveDownloads() {
    const wrap = $('#active-downloads-wrap');
    const listEl = $('#active-downloads-list');
    const navBadge = $('#badge-dl-active');
    const items = Array.from(state.activeDownloads.values());

    const inFlight = items.filter(x => x.stage === 'downloading' || x.stage === 'organizing');
    if (navBadge) {
      if (inFlight.length) {
        const first = inFlight[0];
        navBadge.textContent = first.stage === 'organizing'
          ? '配词中'
          : (first.total_bytes > 0 ? `⬇ ${first.percent}%` : `⬇ ${fmtBytes(first.downloaded_bytes)}`);
        navBadge.classList.remove('hidden');
      } else {
        navBadge.classList.add('hidden');
      }
    }

    if (!wrap || !listEl) return;
    if (!items.length) {
      wrap.classList.add('hidden');
      listEl.innerHTML = '';
      return;
    }
    wrap.classList.remove('hidden');
    listEl.innerHTML = '';

    const stageLabel = {
      downloading: '正在下载',
      organizing: '自动洗标配词中',
      done: '✅ 已入库',
      failed: '❌ 下载失败',
    };

    for (const item of items) {
      const card = document.createElement('div');
      card.className = 'dl-prog-card';
      const indet = item.stage === 'downloading' && (!item.total_bytes || item.total_bytes === 0);
      const pct = item.stage === 'done' || item.stage === 'organizing' ? 100 : (item.percent || 0);
      const sizeStr = item.total_bytes > 0
        ? `${fmtBytes(item.downloaded_bytes)} / ${fmtBytes(item.total_bytes)} (${pct}%)`
        : `${fmtBytes(item.downloaded_bytes)} 已下载`;
      const speedStr = item.stage === 'downloading' && item.speed_bps > 0
        ? `${fmtBytes(item.speed_bps)}/s`
        : (item.stage === 'organizing' ? '正在补封面与精准歌词...' : '');

      card.innerHTML = `
        <div class="dl-prog-top">
          <div class="dl-prog-name" title="${escapeHtml(item.filename)}">${escapeHtml(item.filename || '新音频')}</div>
          <span class="dl-prog-stage dl-stage-${item.stage || 'downloading'}">${stageLabel[item.stage] || '处理中'}</span>
        </div>
        <div class="dl-prog-track">
          <div class="dl-prog-fill ${indet ? 'indeterminate' : ''}" style="width:${pct}%"></div>
        </div>
        <div class="dl-prog-meta">
          <span>${sizeStr}</span>
          <span>${speedStr}</span>
        </div>
      `;
      listEl.appendChild(card);
    }
  }

  async function confirmAndDeleteTrack(path, displayName, sizeMb, skipConfirm = false) {
    const sizeTip = sizeMb > 0 ? `（${fmtSizeMb(sizeMb)}）` : '';
    if (!skipConfirm && !confirm(`确定永久删除本地文件「${displayName}」${sizeTip}及同名 .lrc 歌词吗？\n此操作不可恢复。`)) {
      return false;
    }
    try {
      const res = await invoke('delete_local_track', { path, deleteFile: true });
      if (state.currentTrack && state.currentTrack.path.toLowerCase() === path.toLowerCase()) {
        state.currentTrack = null;
        state.playing = false;
        state.lyrics = [];
        state.activeLyricIdx = -1;
        $('#bar-title').textContent = '未在播放';
        $('#bar-artist').textContent = '单击封面或双击任意歌曲开始聆听';
        $('#bar-codec').classList.add('hidden');
        $('#bar-live-lyric').classList.add('hidden');
        $('#time-cur').textContent = '00:00';
        $('#time-dur').textContent = '00:00';
        $('#seek-fill').style.width = '0%';
        $('#seek-thumb').style.left = '0%';
        updatePlayUI();
      }
      state.queue = state.queue.filter(t => t.path.toLowerCase() !== path.toLowerCase());
      state.downloads = res.downloads || state.downloads;
      await loadLibrary(false);
      toast(`🗑 已删除「${displayName}」，释放 ${res.freed_mb} MB 空间`);
      return true;
    } catch (err) {
      toast('删除失败：' + err);
      return false;
    }
  }

  function renderSitesView() {
    const dlDirEl = $('#sites-download-dir-path');
    if (dlDirEl) {
      dlDirEl.textContent = state.userData.settings?.download_dir || '未配置';
      dlDirEl.title = dlDirEl.textContent;
    }
    renderActiveDownloads();

    const grid = $('#sites-grid');
    grid.innerHTML = '';
    for (const s of state.sites) {
      const card = document.createElement('div');
      card.className = 'site-card';
      card.innerHTML = `
        <div class="site-card-top">
          <div>
            <div class="site-card-name">${escapeHtml(s.name)}</div>
            <div class="site-card-url">${escapeHtml(s.url)}</div>
          </div>
          <div style="display:flex;gap:4px">
            <button class="row-icon-btn" data-sact="edit" title="编辑站点">✎</button>
            <button class="row-icon-btn" data-sact="del" title="删除站点">✕</button>
          </div>
        </div>
        <div class="site-card-note">${escapeHtml(s.note || '支持直接下载无损音频并自动入库配词')}</div>
        <div class="site-card-actions">
          <button class="primary-btn btn-sm" data-sact="open">🚀 软件内净化打开</button>
          <button class="secondary-btn btn-sm" data-sact="browser">↗ 系统浏览器打开</button>
        </div>
      `;
      card.addEventListener('click', async (e) => {
        const btn = e.target.closest('[data-sact]');
        if (!btn) return;
        const act = btn.dataset.sact;
        if (act === 'open') {
          try {
            await invoke('open_site_window', { name: s.name, url: s.url });
            toast(`已打开「${s.name}」净化窗口（下载将自动保存到设定目录并配词）`);
          } catch (err) {
            toast('打开失败：' + err);
          }
        } else if (act === 'browser') {
          invoke('open_in_system_browser', { url: s.url }).catch(() => {});
        } else if (act === 'edit') {
          state.editingSiteId = s.id;
          $('#site-name-in').value = s.name;
          $('#site-url-in').value = s.url;
          $('#site-note-in').value = s.note || '';
          $('#add-site-form').classList.remove('hidden');
        } else if (act === 'del') {
          if (confirm(`确定移除站点「${s.name}」吗？`)) {
            state.sites = await invoke('manage_sites', { action: 'delete', id: s.id });
            renderSitesView();
            toast('已删除站点');
          }
        }
      });
      grid.appendChild(card);
    }

    const headEl = $('#downloads-heading');
    const dlBox = $('#downloads-list');
    if (!state.downloads.length) {
      if (headEl) headEl.textContent = '📥 最近外站下载记录';
      dlBox.innerHTML = `<div class="muted-sm" style="padding:14px 4px">暂无外站下载记录。点击上方站点「软件内净化打开」，下载的无损音频会实时显示进度、大小并自动加入你的曲库。</div>`;
      return;
    }
    const totalMb = state.downloads.reduce((acc, d) => acc + (d.size_mb || 0), 0);
    if (headEl) {
      headEl.textContent = `📥 最近外站下载记录（共 ${state.downloads.length} 首 · 合计 ${totalMb.toFixed(1)} MB）`;
    }
    dlBox.innerHTML = '';
    for (const d of state.downloads) {
      const row = document.createElement('div');
      row.className = 'dl-row';
      const displayTitle = d.artist && d.title ? `${d.artist} - ${d.title}` : d.filename;
      const diffTxt = d.dur_diff != null ? ` · 歌词时长差 Δ${d.dur_diff}s` : '';
      const codecHtml = d.codec ? `<span class="tag-codec tag-${escapeHtml(d.codec)}">${escapeHtml(d.codec)}</span>` : '';
      const sizeHtml = d.size_mb > 0 ? `<span class="dl-size-pill">${fmtSizeMb(d.size_mb)}</span>` : '';
      row.innerHTML = `
        <div class="dl-main">
          <div class="dl-title-line">
            <span class="dl-title">${escapeHtml(displayTitle)}</span>
            ${codecHtml}
            ${sizeHtml}
          </div>
          <div class="dl-sub">${escapeHtml(d.status)}${diffTxt}</div>
        </div>
        <div class="dl-actions">
          <button class="secondary-btn btn-sm" data-dlact="play">▶ 播放</button>
          <button class="secondary-btn btn-sm" data-dlact="reveal" title="在资源管理器中定位">📂</button>
          <button class="danger-btn btn-sm" data-dlact="delete" title="删除本地文件（含 .lrc）">🗑 删除</button>
        </div>
      `;
      row.addEventListener('click', async (e) => {
        const btn = e.target.closest('[data-dlact]');
        if (!btn) return;
        const act = btn.dataset.dlact;
        const match = state.tracks.find(t => t.path.toLowerCase() === d.path.toLowerCase() || t.filename === d.filename);
        if (act === 'play') {
          if (match) playFromList([match], 0);
          else toast('文件不在当前曲库中，可点击右上角「刷新」重新扫描');
        } else if (act === 'reveal') {
          if (match) invoke('reveal_in_explorer', { id: match.id }).catch(() => {});
          else invoke('open_folder_in_explorer', { dir: parentDirOf(d.path) }).catch(() => {});
        } else if (act === 'delete') {
          await confirmAndDeleteTrack(d.path, displayTitle, d.size_mb || 0);
        }
      });
      dlBox.appendChild(row);
    }
  }

  // ===== Settings View =====
  function renderSettingsView() {
    renderThemeSwatches();
    applyLyricsStyle();
    const sel = $('#set-device-select');
    sel.innerHTML = `<option value="">系统默认 WASAPI 设备</option>`;
    for (const dev of state.devices) {
      const opt = document.createElement('option');
      opt.value = dev.name;
      opt.textContent = dev.name + (dev.is_default ? ' (系统默认)' : '');
      sel.appendChild(opt);
    }
    sel.value = state.userData.settings.output_device || '';

    const cb = state.userData.settings.close_behavior || 'ask';
    $$('input[name="close_behavior"]').forEach(r => { r.checked = (r.value === cb); });
    $('#set-global-shortcuts').checked = !!state.userData.settings.global_shortcuts;
    $('#set-auto-organize').checked = !!state.userData.settings.auto_organize_downloads;
    $('#set-rename-organize').checked = !!state.userData.settings.rename_on_organize;
    const dlInput = $('#set-download-dir');
    if (dlInput) dlInput.value = state.userData.settings.download_dir || '';
    $('#set-music-dirs').value = (state.userData.music_dirs || []).join('\n');
  }

  async function persistSettings(patch) {
    state.userData.settings = { ...state.userData.settings, ...patch };
    state.userData.settings = await invoke('update_settings', { settings: state.userData.settings });
  }

  function renderOrganizerStats() {
    const total = state.tracks.length;
    const withCov = state.tracks.filter(t => t.has_cover).length;
    const withLrc = state.tracks.filter(t => t.has_lrc).length;
    const lossless = state.tracks.filter(t => t.codec !== 'MP3').length;
    $('#org-stats').innerHTML = `
      <div class="stat-box"><div class="stat-val">${total}</div><div class="stat-lbl">曲库总曲目</div></div>
      <div class="stat-box"><div class="stat-val" style="color:var(--green)">${lossless}</div><div class="stat-lbl">无损音频 (WAV/APE/FLAC)</div></div>
      <div class="stat-box"><div class="stat-val" style="color:var(--amber)">${withCov}/${total}</div><div class="stat-lbl">高清内嵌封面</div></div>
      <div class="stat-box"><div class="stat-val" style="color:#7dd3fc">${withLrc}/${total}</div><div class="stat-lbl">精准时长 .lrc 歌词</div></div>
    `;
  }

  // ===== Pure Rust WASAPI Playback =====
  function playFromList(list, index) {
    state.queue = [...list];
    state.queueIndex = index;
    const tr = state.queue[index];
    if (tr) loadTrack(tr, true);
  }

  async function loadTrack(tr, autoPlay = true) {
    state.currentTrack = tr;
    state.activeLyricIdx = -1;
    state.lyrics = [];
    state.lyricsOffsetMs = 0;
    state.currentTime = 0;
    state.duration = tr.duration;

    const cUrl = coverUrl(tr.id, false);
    $('#bar-cover').src = cUrl;
    $('#big-cover').src = cUrl;
    $('#bar-title').textContent = tr.title;
    $('#bar-artist').textContent = `${tr.artist} · ${tr.album}`;
    $('#big-title').textContent = tr.title;
    $('#big-artist').textContent = `${tr.artist} — ${tr.album}`;
    const srKhz = (tr.sample_rate / 1000).toFixed(1).replace(/\.0$/, '');
    $('#big-spec').textContent = `${tr.codec} · ${srKhz}kHz${tr.bits ? ` / ${tr.bits}bit` : ''} · ${tr.size_mb}MB · WASAPI 无损`;
    $('#bar-codec').textContent = `${tr.codec} · ${srKhz}kHz`;
    $('#bar-codec').classList.remove('hidden');
    $('#time-dur').textContent = fmtTime(tr.duration);
    $('#time-cur').textContent = '00:00';
    $('#seek-fill').style.width = '0%';
    $('#seek-thumb').style.left = '0%';
    updateBarFav();

    $('#lyrics-ambient-bg').style.backgroundImage = `url("${cUrl}")`;
    invoke('get_dominant_color', { id: tr.id }).then((rgb) => {
      if (rgb && rgb.length === 3) {
        $('#lyrics-ambient-bg').style.backgroundColor = `rgb(${rgb[0]}, ${rgb[1]}, ${rgb[2]})`;
      }
    }).catch(() => {});

    try {
      const st = await invoke('audio_play_track', { id: tr.id, autoPlay });
      state.playing = !!st.playing;
      updatePlayUI();
      if (autoPlay) {
        const rec = [tr.id, ...(state.userData.recent || []).filter(x => x !== tr.id)].slice(0, 80);
        state.userData.recent = rec;
        renderSidebarBadges();
      }
    } catch (err) {
      toast('播放失败：' + err);
    }

    await loadLyricsFor(tr.id);
    pushDesktopLyricsNow(true);
    renderCurrentView();
    renderQueueDrawer();
  }

  async function loadLyricsFor(tid) {
    try {
      const data = await invoke('get_lyrics', { id: tid });
      if (state.currentTrack?.id !== tid) return;
      state.lyrics = data.lines || [];
      state.lyricsOffsetMs = data.offset_ms || 0;
      renderLyricsList();
      updateOffsetDisplay();
      syncLyricsToTime(state.currentTime, true);
    } catch {
      state.lyrics = [];
      renderLyricsList();
    }
  }

  function renderLyricsList() {
    const box = $('#lyrics-scroll');
    if (!state.lyrics.length) {
      box.innerHTML = `<div class="lyrics-empty">暂无本地歌词，点击右上角「换一版歌词」一键匹配</div>`;
      return;
    }
    const frag = document.createDocumentFragment();
    state.lyrics.forEach((ln, idx) => {
      const div = document.createElement('div');
      div.className = 'lyric-line';
      div.textContent = ln.text;
      div.addEventListener('click', () => {
        const targetTime = Math.max(0, ln.time - state.lyricsOffsetMs / 1000);
        invoke('audio_seek', { seconds: targetTime });
        if (!state.playing) invoke('audio_resume');
        state.manualScrollUntil = 0;
        syncLyricsToTime(targetTime, true);
      });
      frag.appendChild(div);
    });
    box.innerHTML = '';
    box.appendChild(frag);
  }

  function updateOffsetDisplay() {
    const absS = (Math.abs(state.lyricsOffsetMs) / 1000).toFixed(1);
    if (state.lyricsOffsetMs > 0) $('#offset-val').textContent = `提前${absS}s`;
    else if (state.lyricsOffsetMs < 0) $('#offset-val').textContent = `延后${absS}s`;
    else $('#offset-val').textContent = '0.0s';
  }

  async function nudgeOffset(deltaMs, reset = false) {
    if (!state.currentTrack) return;
    state.lyricsOffsetMs = reset ? 0 : state.lyricsOffsetMs + deltaMs;
    updateOffsetDisplay();
    syncLyricsToTime(state.currentTime, true);
    try {
      await invoke('set_lyrics_offset', { id: state.currentTrack.id, offsetMs: state.lyricsOffsetMs });
      toast(`歌词时间轴已调整为「${$('#offset-val').textContent}」并保存到 .lrc`);
    } catch (e) {
      toast('保存歌词偏移失败：' + e);
    }
  }

  function countVocalUnits(text) {
    let units = 0;
    for (const ch of String(text || '')) {
      if (/[\u4e00-\u9fff\u3040-\u30ff\uac00-\ud7af]/.test(ch)) units += 1.0;
      else if (/[a-zA-Z0-9]/.test(ch)) units += 0.35;
    }
    return Math.max(3, units);
  }

  function computeLineSpan(idx) {
    if (idx < 0 || !state.lyrics[idx]) return { start: 0, end: 0 };
    const start = state.lyrics[idx].time;
    const rawEnd = (idx + 1 < state.lyrics.length)
      ? state.lyrics[idx + 1].time
      : Math.max(start + 4.0, state.duration || (start + 6.0));
    const rawDur = Math.max(0.4, rawEnd - start);
    const units = countVocalUnits(state.lyrics[idx].text);
    const maxNatural = Math.max(3.6, units * 0.65 + 1.8);
    const sweepDur = rawDur > maxNatural + 2.5 ? maxNatural : Math.max(0.4, rawDur - 0.08);
    return { start, end: start + sweepDur };
  }

  function getSmoothEffectiveTime() {
    const dt = state.playing ? Math.min(0.35, (performance.now() - state.anchorPerfMs) / 1000) : 0;
    return state.anchorAudioTime + dt + (state.lyricsOffsetMs / 1000);
  }

  function rebuildActiveKaraokeLine(idx) {
    const lines = $$('#lyrics-scroll .lyric-line');
    state.karaokeCharEls = [];
    const karaoke = state.userData.settings?.lyrics_karaoke !== false;
    lines.forEach((el, i) => {
      if (i !== idx && el.dataset.kBuilt === '1') {
        el.textContent = state.lyrics[i]?.text || el.textContent;
        el.dataset.kBuilt = '0';
        el.classList.remove('karaoke-active');
      }
    });
    if (idx < 0 || !lines[idx] || !state.lyrics[idx]) return;
    const activeEl = lines[idx];
    if (!karaoke) {
      activeEl.textContent = state.lyrics[idx].text;
      activeEl.dataset.kBuilt = '0';
      activeEl.classList.remove('karaoke-active');
      return;
    }
    activeEl.classList.add('karaoke-active');
    activeEl.dataset.kBuilt = '1';
    const chars = Array.from(state.lyrics[idx].text);
    const frag = document.createDocumentFragment();
    const spans = [];
    for (const ch of chars) {
      const sp = document.createElement('span');
      sp.className = 'k-ch k-todo';
      sp.textContent = ch;
      frag.appendChild(sp);
      spans.push(sp);
    }
    activeEl.innerHTML = '';
    activeEl.appendChild(frag);
    state.karaokeCharEls = spans;
  }

  function updateFullscreenKaraoke() {
    const karaoke = state.userData.settings?.lyrics_karaoke !== false;
    if (!karaoke || state.activeLyricIdx < 0 || !state.karaokeCharEls.length) return;
    const span = state.activeLineEnd - state.activeLineStart;
    if (span <= 0.05) return;
    const eff = getSmoothEffectiveTime();
    const prog = Math.max(0, Math.min(1, (eff - state.activeLineStart) / span));
    const total = state.karaokeCharEls.length;
    const pos = prog * total;
    const fullCnt = Math.floor(pos);
    const midFrac = ((pos - fullCnt) * 100).toFixed(1) + '%';
    for (let i = 0; i < total; i++) {
      const el = state.karaokeCharEls[i];
      if (i < fullCnt) {
        if (el.className !== 'k-ch k-done') el.className = 'k-ch k-done';
      } else if (i === fullCnt && prog < 1) {
        if (el.className !== 'k-ch k-mid') el.className = 'k-ch k-mid';
        el.style.setProperty('--cp', midFrac);
      } else {
        if (el.className !== 'k-ch k-todo') el.className = 'k-ch k-todo';
      }
    }
  }

  function karaokeAnimFrame() {
    if (state.playing && state.activeLyricIdx >= 0 && !$('#lyrics-overlay').classList.contains('hidden')) {
      updateFullscreenKaraoke();
    }
    requestAnimationFrame(karaokeAnimFrame);
  }
  requestAnimationFrame(karaokeAnimFrame);

  function pushDesktopLyricsNow(force = false) {
    const curLine = (state.activeLyricIdx >= 0 && state.lyrics[state.activeLyricIdx]) ? state.lyrics[state.activeLyricIdx].text : '';
    const nxtLine = (state.activeLyricIdx >= 0 && state.lyrics[state.activeLyricIdx + 1]) ? state.lyrics[state.activeLyricIdx + 1].text : '';
    const barLrc = $('#bar-live-lyric');
    if (barLrc) {
      if (state.currentTrack) {
        barLrc.textContent = curLine ? `♪ ${curLine}` : (state.lyrics.length ? `♪ ${state.lyrics[0].text}` : '♪ 点击打开全屏歌词');
        barLrc.classList.remove('hidden');
      } else {
        barLrc.classList.add('hidden');
      }
    }
    if (!state.desktopLyricsOpen) return;
    const s = state.userData.settings || {};
    const playedColor = s.lyrics_played_color || '#ff4d5a';
    const unplayedColor = s.lyrics_unplayed_color || '#f1f5f9';
    const karaoke = s.lyrics_karaoke !== false;
    const key = `${state.playing}|${state.currentTrack?.id}|${curLine}|${nxtLine}|${s.lyrics_theme}|${playedColor}|${unplayedColor}|${karaoke}`;
    const nowMs = performance.now();
    if (!force && key === state.lastPushedDeskKey && (nowMs - state.lastDeskSyncMs) < 1200) return;
    state.lastPushedDeskKey = key;
    state.lastDeskSyncMs = nowMs;
    invoke('push_desktop_lyrics', {
      payload: {
        playing: state.playing,
        title: state.currentTrack?.title || '',
        artist: state.currentTrack?.artist || '',
        current_line: curLine,
        next_line: nxtLine,
        locked: state.desktopLyricsLocked,
        theme: s.lyrics_theme || 'coral',
        played_color: playedColor,
        unplayed_color: unplayedColor,
        karaoke,
        line_start: state.activeLineStart,
        line_end: state.activeLineEnd,
        current_time: getSmoothEffectiveTime(),
      },
    }).catch(() => {});
  }

  function syncLyricsToTime(currentTime, forceScroll = false) {
    if (!state.lyrics.length) return;
    const effTime = currentTime + (state.lyricsOffsetMs / 1000);
    let idx = -1;
    for (let i = 0; i < state.lyrics.length; i++) {
      if (state.lyrics[i].time <= effTime + 0.08) idx = i;
      else break;
    }
    if (idx !== state.activeLyricIdx || forceScroll) {
      const changed = idx !== state.activeLyricIdx;
      state.activeLyricIdx = idx;
      const span = computeLineSpan(idx);
      state.activeLineStart = span.start;
      state.activeLineEnd = span.end;

      const lines = $$('#lyrics-scroll .lyric-line');
      lines.forEach((el, i) => {
        el.classList.toggle('active', i === idx);
        el.classList.toggle('past', i < idx);
      });
      if (changed || forceScroll) {
        rebuildActiveKaraokeLine(idx);
        updateFullscreenKaraoke();
      }
      if (idx >= 0 && lines[idx] && (forceScroll || Date.now() > state.manualScrollUntil)) {
        const container = $('#lyrics-scroll');
        const targetTop = lines[idx].offsetTop - container.clientHeight * 0.42;
        container.scrollTo({ top: Math.max(0, targetTop), behavior: forceScroll ? 'auto' : 'smooth' });
      }
      pushDesktopLyricsNow(changed || forceScroll);
    } else if (state.desktopLyricsOpen && (performance.now() - state.lastDeskSyncMs) > 1200) {
      pushDesktopLyricsNow(false);
    }
  }

  function getNextIndex(manual = false) {
    const n = state.queue.length;
    if (!n) return -1;
    const mode = state.userData.settings?.play_mode || 'order';
    if (!manual && mode === 'repeat_one') return state.queueIndex;
    if (mode === 'shuffle' && n > 1) {
      let r = state.queueIndex;
      while (r === state.queueIndex) r = Math.floor(Math.random() * n);
      return r;
    }
    return (state.queueIndex + 1) % n;
  }

  function ensureQueueReady() {
    if (state.queue.length <= 1 && state.tracks.length > 1) {
      const vis = getVisibleTracks();
      state.queue = vis.length > 1 ? vis : [...state.tracks];
      if (state.currentTrack) {
        state.queueIndex = Math.max(0, state.queue.findIndex(x => x.id === state.currentTrack.id));
      }
    }
  }

  function playNext(manual = false) {
    ensureQueueReady();
    if (!state.queue.length) {
      const vis = getVisibleTracks();
      if (vis.length) playFromList(vis, 0);
      return;
    }
    const idx = getNextIndex(manual);
    if (idx >= 0) {
      state.queueIndex = idx;
      loadTrack(state.queue[idx], true);
    }
  }

  function playPrev() {
    ensureQueueReady();
    if (!state.queue.length) return;
    if (state.currentTime > 4) {
      invoke('audio_seek', { seconds: 0 });
      return;
    }
    const n = state.queue.length;
    state.queueIndex = (state.queueIndex - 1 + n) % n;
    loadTrack(state.queue[state.queueIndex], true);
  }

  async function togglePlay() {
    if (!state.currentTrack) {
      const vis = getVisibleTracks();
      if (vis.length) playFromList(vis, 0);
      return;
    }
    state.playing = await invoke('audio_toggle_play');
    updatePlayUI();
    pushDesktopLyricsNow(true);
  }

  function updatePlayUI() {
    $('#btn-play').textContent = state.playing ? '⏸' : '▶';
    $('#big-cover-wrap').classList.toggle('paused', !state.playing);
    $$('.eq-bars').forEach(el => el.classList.toggle('paused', !state.playing));
  }

  const MODE_ICONS = {
    order: `<svg class="mode-svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><polyline points="17 1 21 5 17 9"/><path d="M3 11V9a4 4 0 0 1 4-4h14"/><polyline points="7 23 3 19 7 15"/><path d="M21 13v2a4 4 0 0 1-4 4H3"/></svg>`,
    shuffle: `<svg class="mode-svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><polyline points="16 3 21 3 21 8"/><line x1="4" y1="20" x2="21" y2="3"/><polyline points="21 16 21 21 16 21"/><line x1="15" y1="15" x2="21" y2="21"/><line x1="4" y1="4" x2="9" y2="9"/></svg>`,
    repeat_one: `<svg class="mode-svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><polyline points="17 1 21 5 17 9"/><path d="M3 11V9a4 4 0 0 1 4-4h14"/><polyline points="7 23 3 19 7 15"/><path d="M21 13v2a4 4 0 0 1-4 4H3"/><text x="12" y="15.2" text-anchor="middle" font-size="9.5" font-weight="800" fill="currentColor" stroke="none">1</text></svg>`,
  };

  function updateModeButton() {
    const mode = state.userData.settings?.play_mode || 'order';
    const btn = $('#btn-mode');
    if (mode === 'shuffle') { btn.innerHTML = MODE_ICONS.shuffle; btn.title = '播放模式：随机播放'; btn.classList.add('active'); }
    else if (mode === 'repeat_one') { btn.innerHTML = MODE_ICONS.repeat_one; btn.title = '播放模式：单曲循环'; btn.classList.add('active'); }
    else { btn.innerHTML = MODE_ICONS.order; btn.title = '播放模式：列表循环'; btn.classList.remove('active'); }
  }

  async function cyclePlayMode() {
    const order = ['order', 'shuffle', 'repeat_one'];
    const labels = { order: '列表顺序播放', shuffle: '随机播放', repeat_one: '单曲循环' };
    const cur = state.userData.settings?.play_mode || 'order';
    const next = order[(order.indexOf(cur) + 1) % order.length];
    await persistSettings({ play_mode: next });
    updateModeButton();
    toast(`已切换：${labels[next]}`);
  }

  function updateBarFav() {
    const liked = state.currentTrack && (state.userData.favorites || []).includes(state.currentTrack.id);
    $('#bar-fav').textContent = liked ? '♥' : '♡';
    $('#bar-fav').classList.toggle('liked', !!liked);
  }

  async function toggleFavorite(tid) {
    if (!tid) return;
    const res = await invoke('toggle_favorite', { id: tid });
    state.userData.favorites = res.favorites;
    renderSidebarBadges();
    updateBarFav();
    renderCurrentView();
    toast(res.is_favorite ? '❤️ 已加入「我喜欢的音乐」' : '已取消红心收藏');
  }

  async function managePlaylist(cmd) {
    state.userData.playlists = await invoke('manage_playlists', { cmd });
    if (cmd.action === 'delete' && state.view === `playlist:${cmd.id}`) switchView('all');
    else { renderPlaylistNav(); renderCurrentView(); }
  }

  function renderQueueDrawer() {
    const box = $('#queue-list');
    $('#queue-count').textContent = `(${state.queue.length})`;
    const frag = document.createDocumentFragment();
    state.queue.forEach((tr, i) => {
      const div = document.createElement('div');
      div.className = 'q-item' + (i === state.queueIndex ? ' active' : '');
      div.innerHTML = `
        <div class="q-meta">
          <div class="q-title">${escapeHtml(tr.title)}</div>
          <div class="q-artist">${escapeHtml(tr.artist)}</div>
        </div>
        <span class="muted-sm">${fmtTime(tr.duration)}</span>
      `;
      div.addEventListener('click', () => { state.queueIndex = i; loadTrack(tr, true); });
      frag.appendChild(div);
    });
    box.innerHTML = '';
    box.appendChild(frag);
  }

  // ===== Context Menu =====
  function showContextMenu(x, y, tr, list) {
    const menu = $('#context-menu');
    const isFav = (state.userData.favorites || []).includes(tr.id);
    const inPl = state.view.startsWith('playlist:') ? state.view.slice(9) : null;
    const pls = state.userData.playlists || [];

    let html = `
      <button class="ctx-item" data-c="play">▶ 立即播放</button>
      <button class="ctx-item" data-c="next">⏭ 下一首播放</button>
      <button class="ctx-item" data-c="fav">${isFav ? '💔 取消喜欢' : '❤️ 加入我喜欢的'}</button>
      <button class="ctx-item" data-c="edit_meta">✎ 编辑歌曲信息 / 封面</button>
      <button class="ctx-item" data-c="lrc">🔍 切换/校准歌词</button>
      <button class="ctx-item" data-c="by_artist">◎ 查看「${escapeHtml(tr.artist)}」全部歌曲</button>
      <button class="ctx-item" data-c="by_album">◉ 查看专辑「${escapeHtml(tr.album)}」</button>
      <button class="ctx-item" data-c="reveal">📂 在文件夹中定位</button>
    `;
    if (inPl) html += `<div class="ctx-sep"></div><button class="ctx-item" data-c="rm_pl">✕ 从当前歌单移除</button>`;
    html += `<div class="ctx-sep"></div><div class="ctx-label">添加到歌单</div>`;
    for (const pl of pls) html += `<button class="ctx-item" data-c="add_pl" data-pl="${pl.id}">＋ ${escapeHtml(pl.name)}</button>`;
    html += `<button class="ctx-item" data-c="new_pl">✦ 新建歌单并加入...</button>`;
    html += `<div class="ctx-sep"></div><button class="ctx-item ctx-danger" data-c="delete_file">🗑 删除本地文件 (${fmtSizeMb(tr.size_mb)})</button>`;

    menu.innerHTML = html;
    menu.classList.remove('hidden');
    menu.style.left = Math.min(x, window.innerWidth - (menu.offsetWidth || 210) - 10) + 'px';
    menu.style.top = Math.min(y, window.innerHeight - (menu.offsetHeight || 300) - 10) + 'px';

    menu.onclick = async (ev) => {
      const btn = ev.target.closest('.ctx-item');
      if (!btn) return;
      menu.classList.add('hidden');
      const cmd = btn.dataset.c;
      if (cmd === 'play') playFromList(list, Math.max(0, list.findIndex(x => x.id === tr.id)));
      else if (cmd === 'next') {
        if (!state.queue.length) { playFromList([tr], 0); return; }
        state.queue.splice(state.queueIndex + 1, 0, tr);
        renderQueueDrawer();
        toast(`已将「${tr.title}」插队到下一首`);
      } else if (cmd === 'fav') toggleFavorite(tr.id);
      else if (cmd === 'edit_meta') openEditTrackModal(tr);
      else if (cmd === 'lrc') openLyricModal(tr);
      else if (cmd === 'by_artist') switchView('artists', { type: 'artist', value: tr.artist });
      else if (cmd === 'by_album') switchView('albums', { type: 'album', value: tr.album });
      else if (cmd === 'reveal') invoke('reveal_in_explorer', { id: tr.id }).catch(() => {});
      else if (cmd === 'rm_pl' && inPl) { await managePlaylist({ action: 'remove_track', id: inPl, trackId: tr.id }); toast('已从歌单移除'); }
      else if (cmd === 'add_pl') { await managePlaylist({ action: 'add_track', id: btn.dataset.pl, trackId: tr.id }); toast('已添加到歌单'); }
      else if (cmd === 'new_pl') {
        const name = prompt('输入新歌单名称：', '我的精选');
        if (name && name.trim()) {
          await managePlaylist({ action: 'create', name: name.trim(), trackIds: [tr.id] });
          toast(`已创建歌单「${name.trim()}」并添加歌曲`);
        }
      } else if (cmd === 'delete_file') {
        await confirmAndDeleteTrack(tr.path, `${tr.artist} - ${tr.title}`, tr.size_mb || 0);
      }
    };
  }

  // ===== Direct Track Metadata & Cover Editor =====
  function openEditTrackModal(tr) {
    if (!tr) return toast('请先选择一首歌曲');
    state.editingTrack = tr;
    state.editingCoverBase64 = null;
    $('#edit-track-file-info').textContent = `${tr.filename} · ${tr.codec} · ${fmtSizeMb(tr.size_mb)}`;
    $('#edit-title').value = tr.title || '';
    $('#edit-artist').value = tr.artist === '未知艺术家' ? '' : (tr.artist || '');
    $('#edit-album').value = tr.album === '单曲' ? '' : (tr.album || '');
    $('#edit-rename-file').checked = true;
    $('#edit-cover-preview').src = coverUrl(tr.id, false);
    $('#edit-cover-file').value = '';
    $('#edit-track-modal').classList.remove('hidden');
    setTimeout(() => $('#edit-title').focus(), 60);
  }

  async function saveEditTrackModal() {
    const tr = state.editingTrack;
    if (!tr) return;
    const title = $('#edit-title').value.trim();
    const artist = $('#edit-artist').value.trim();
    const album = $('#edit-album').value.trim();
    const renameFile = $('#edit-rename-file').checked;
    if (!title) return toast('歌曲名称不能为空');

    const btn = $('#btn-save-edit-track');
    btn.disabled = true;
    btn.textContent = '保存中...';
    try {
      const res = await invoke('edit_track_metadata', {
        req: {
          id: tr.id,
          title,
          artist,
          album,
          rename_file: renameFile,
          cover_base64: state.editingCoverBase64,
        },
      });
      if (res.cover_updated || res.renamed) {
        const now = Date.now();
        state.coverBust.set(res.old_id, now);
        state.coverBust.set(res.new_id, now);
      }
      await loadLibrary(false);
      const updated = state.trackMap.get(res.new_id) || res.track;
      if (updated) {
        state.queue = state.queue.map(q => (q.id === res.old_id ? updated : q));
        if (state.currentTrack && state.currentTrack.id === res.old_id) {
          state.currentTrack = updated;
          const cUrl = coverUrl(updated.id, false);
          $('#bar-cover').src = cUrl;
          $('#big-cover').src = cUrl;
          $('#bar-title').textContent = updated.title;
          $('#bar-artist').textContent = `${updated.artist} · ${updated.album}`;
          $('#big-title').textContent = updated.title;
          $('#big-artist').textContent = `${updated.artist} — ${updated.album}`;
          $('#lyrics-ambient-bg').style.backgroundImage = `url("${cUrl}")`;
          pushDesktopLyricsNow(true);
        }
        renderQueueDrawer();
      }
      $('#edit-track-modal').classList.add('hidden');
      toast(`✓ 已保存「${artist ? `${artist} - ` : ''}${title}」${res.renamed ? '并同步重命名文件' : ''}`);
    } catch (err) {
      toast('保存失败：' + err);
    } finally {
      btn.disabled = false;
      btn.textContent = '✓ 保存并写入本地标签';
    }
  }

  // ===== Online Lyric Switcher Modal =====
  async function openLyricModal(tr) {
    if (!tr) return toast('请先选择一首歌曲');
    state.lrcModalTrackId = tr.id;
    $('#lrc-modal').classList.remove('hidden');
    $('#lrc-modal-target').textContent = `当前歌曲：${tr.artist} - ${tr.title}（真实时长 ${fmtTime(tr.duration)} / ${tr.duration.toFixed(1)}s）`;
    $('#lrc-q-artist').value = tr.artist;
    $('#lrc-q-title').value = tr.title;
    $('#lrc-preview-text').textContent = '点击左侧任意候选版本查看歌词预览...';
    await runLyricSearch();
  }

  async function runLyricSearch() {
    const tid = state.lrcModalTrackId;
    const ar = $('#lrc-q-artist').value.trim();
    const ti = $('#lrc-q-title').value.trim();
    const box = $('#lrc-cand-list');
    box.innerHTML = `<div style="padding:24px;color:var(--text-2)">正在从酷狗 / QQ音乐 / 网易云按时长精准搜索...</div>`;
    try {
      const cands = await invoke('search_lyrics_online', { id: tid, artist: ar, title: ti });
      if (!cands.length) {
        box.innerHTML = `<div style="padding:24px;color:var(--text-3)">未找到候选歌词，可以尝试简化歌名或歌手后重试</div>`;
        return;
      }
      box.innerHTML = '';
      const srcName = { kugou: '酷狗', qq: 'QQ音乐', netease: '网易云' };
      cands.forEach((c) => {
        const card = document.createElement('div');
        card.className = 'cand-card';
        const diff = c.dur_diff;
        let diffCls = 'diff-ok', diffStr = '未知时长';
        if (diff !== null && diff !== undefined) {
          diffStr = `Δ${diff.toFixed(1)}s`;
          diffCls = diff <= 2.0 ? 'diff-good' : (diff <= 5.0 ? 'diff-ok' : 'diff-bad');
        }
        card.innerHTML = `
          <div class="cand-top">
            <span class="cand-title">${escapeHtml(c.title)}</span>
            <span class="diff-badge ${diffCls}">${diffStr}</span>
          </div>
          <div class="cand-sub">
            <span>${escapeHtml(c.artist)}${c.album ? ' · ' + escapeHtml(c.album) : ''}</span>
            <span>${srcName[c.source] || c.source} · ${fmtTime(c.duration)}</span>
          </div>
          <button class="cand-apply-btn">✓ 应用并保存到本地 .lrc</button>
        `;
        card.addEventListener('click', async (e) => {
          if (e.target.classList.contains('cand-apply-btn')) {
            e.stopPropagation();
            e.target.textContent = '保存中...';
            try {
              const parsed = await invoke('apply_lyric_candidate', { id: tid, candidate: c });
              toast('✓ 歌词已精准替换并保存到本地 .lrc！');
              $('#lrc-modal').classList.add('hidden');
              if (state.currentTrack?.id === tid) {
                state.lyrics = parsed.lines || [];
                state.lyricsOffsetMs = parsed.offset_ms || 0;
                renderLyricsList();
                updateOffsetDisplay();
                syncLyricsToTime(state.currentTime, true);
              }
            } catch (err) {
              toast('应用失败：' + err);
              e.target.textContent = '✓ 应用并保存到本地 .lrc';
            }
            return;
          }
          $$('.cand-card').forEach(x => x.classList.remove('selected'));
          card.classList.add('selected');
          $('#lrc-preview-text').textContent = '加载预览中...';
          const raw = await invoke('preview_lyric_candidate', { candidate: c });
          $('#lrc-preview-text').textContent = raw || '（该源未返回有效歌词）';
        });
        box.appendChild(card);
      });
    } catch (e) {
      box.innerHTML = `<div style="padding:24px;color:var(--accent)">搜索失败：${escapeHtml(String(e))}</div>`;
    }
  }

  async function toggleDesktopLyrics() {
    try {
      const open = await invoke('toggle_desktop_lyrics');
      state.desktopLyricsOpen = open;
      $('#btn-desktop-lrc').classList.toggle('active', open);
      if (open) setTimeout(() => pushDesktopLyricsNow(true), 250);
      toast(open ? '✓ 透明桌面悬浮歌词已开启（悬停可拖动/锁定）' : '已关闭桌面悬浮歌词');
    } catch (e) {
      toast('桌面歌词切换失败：' + e);
    }
  }

  // ===== Tauri Backend Event Listeners =====
  listen('playback-tick', (ev) => {
    const st = ev.payload;
    if (!st) return;
    if (st.error) {
      toast('⚠️ ' + st.error);
    }
    // Ignore stale ticks from previous track right after rapid switching
    if (state.currentTrack && st.track_id && st.track_id !== state.currentTrack.id) return;
    const wasPlaying = state.playing;
    state.playing = !!st.playing;
    state.currentTime = st.current_time || 0;
    state.duration = st.duration || state.currentTrack?.duration || 0;
    state.anchorAudioTime = state.currentTime;
    state.anchorPerfMs = performance.now();
    if (wasPlaying !== state.playing) {
      updatePlayUI();
      pushDesktopLyricsNow(true);
    }
    if (!draggingSeek && state.duration > 0) {
      const pct = Math.min(100, (state.currentTime / state.duration) * 100);
      $('#seek-fill').style.width = pct + '%';
      $('#seek-thumb').style.left = pct + '%';
      $('#time-cur').textContent = fmtTime(state.currentTime);
      $('#time-dur').textContent = fmtTime(state.duration);
    }
    if (state.playing) syncLyricsToTime(state.currentTime);
  });

  listen('track-ended', (ev) => {
    if (!state.currentTrack || !ev.payload || ev.payload === state.currentTrack.id) {
      playNext(false);
    }
  });

  listen('lyrics-style-changed', (ev) => {
    const p = ev.payload;
    if (!p) return;
    if (p.theme) state.userData.settings.lyrics_theme = p.theme;
    if (p.played_color) state.userData.settings.lyrics_played_color = p.played_color;
    if (p.unplayed_color) state.userData.settings.lyrics_unplayed_color = p.unplayed_color;
    if (typeof p.karaoke === 'boolean') state.userData.settings.lyrics_karaoke = p.karaoke;
    applyLyricsStyle();
    renderThemeSwatches();
    if (state.activeLyricIdx >= 0) {
      rebuildActiveKaraokeLine(state.activeLyricIdx);
      updateFullscreenKaraoke();
    }
  });

  listen('remote-control', (ev) => {
    const cmd = ev.payload?.cmd;
    if (cmd === 'toggle') togglePlay();
    else if (cmd === 'next') playNext(true);
    else if (cmd === 'prev') playPrev();
    else if (cmd === 'desktop_lyrics') toggleDesktopLyrics();
  });

  listen('app-close-requested', () => {
    $('#close-remember-check').checked = false;
    $('#close-modal').classList.remove('hidden');
  });

  listen('desktop-lyrics-status', (ev) => {
    state.desktopLyricsOpen = !!ev.payload?.open;
    state.desktopLyricsLocked = !!ev.payload?.locked;
    $('#btn-desktop-lrc').classList.toggle('active', state.desktopLyricsOpen);
    $('#btn-unlock-desk-lrc').classList.toggle('hidden', !(state.desktopLyricsOpen && state.desktopLyricsLocked));
  });

  listen('site-popup-blocked', () => toast('🛡 已自动拦截外站无关广告弹窗'));

  listen('download-started', (ev) => {
    const p = ev.payload || {};
    if (p.id) {
      state.activeDownloads.set(p.id, {
        id: p.id,
        filename: p.filename || '新音频',
        downloaded_bytes: 0,
        total_bytes: 0,
        percent: 0,
        speed_bps: 0,
        stage: 'downloading',
      });
      renderActiveDownloads();
    }
    toast(`⬇ 开始下载到设定目录：${p.filename || '新音频'}`);
  });

  listen('download-progress', (ev) => {
    const p = ev.payload;
    if (!p || !p.id) return;
    state.activeDownloads.set(p.id, p);
    renderActiveDownloads();
    if (p.stage === 'done' || p.stage === 'failed') {
      const doneId = p.id;
      setTimeout(() => {
        const cur = state.activeDownloads.get(doneId);
        if (cur && (cur.stage === 'done' || cur.stage === 'failed')) {
          state.activeDownloads.delete(doneId);
          renderActiveDownloads();
        }
      }, 6000);
    }
  });

  listen('download-organized', async (ev) => {
    const rec = ev.payload;
    await loadLibrary(false);
    const label = rec?.artist && rec?.title ? `${rec.artist} - ${rec.title}` : (rec?.filename || '新歌');
    const sz = rec?.size_mb ? ` (${fmtSizeMb(rec.size_mb)})` : '';
    toast(`✅ 新歌已入库并配好封面歌词：${label}${sz}`);
  });

  listen('organize-progress', (ev) => {
    const { done, total, current } = ev.payload || {};
    const pct = total > 0 ? Math.round((done / total) * 100) : 100;
    $('#org-progress-fill').style.width = pct + '%';
    $('#org-progress-text').textContent = done < total ? `正在整理 (${done}/${total})：${current}` : '整理完成！';
  });

  // ===== UI Event Bindings =====
  const seekBar = $('#seek-bar');
  function calcSeekPct(ev) {
    const rect = seekBar.getBoundingClientRect();
    return Math.max(0, Math.min(1, (ev.clientX - rect.left) / rect.width));
  }
  seekBar.addEventListener('mousedown', (e) => {
    draggingSeek = true;
    seekBar.classList.add('dragging');
    const p = calcSeekPct(e);
    $('#seek-fill').style.width = (p * 100) + '%';
    $('#seek-thumb').style.left = (p * 100) + '%';
  });
  window.addEventListener('mousemove', (e) => {
    if (!draggingSeek) return;
    const p = calcSeekPct(e);
    $('#seek-fill').style.width = (p * 100) + '%';
    $('#seek-thumb').style.left = (p * 100) + '%';
    $('#time-cur').textContent = fmtTime(p * state.duration);
  });
  window.addEventListener('mouseup', (e) => {
    if (!draggingSeek) return;
    draggingSeek = false;
    seekBar.classList.remove('dragging');
    const p = calcSeekPct(e);
    if (state.duration > 0) {
      const target = p * state.duration;
      state.currentTime = target;
      state.anchorAudioTime = target;
      state.anchorPerfMs = performance.now();
      invoke('audio_seek', { seconds: target });
      syncLyricsToTime(target, true);
    }
  });

  $('#lyrics-scroll').addEventListener('wheel', () => { state.manualScrollUntil = Date.now() + 4000; }, { passive: true });

  $$('.sidebar .nav-item[data-view]').forEach(btn => btn.addEventListener('click', () => switchView(btn.dataset.view)));
  $('#btn-back-subview').addEventListener('click', () => switchView(state.view, null));

  $('#btn-new-playlist').addEventListener('click', () => {
    const name = prompt('请输入新歌单名称：');
    if (name && name.trim()) {
      managePlaylist({ action: 'create', name: name.trim() });
      toast(`已新建歌单「${name.trim()}」`);
    }
  });

  $('#search-input').addEventListener('input', (e) => {
    state.search = e.target.value;
    $('#search-clear').classList.toggle('hidden', !state.search);
    renderCurrentView();
  });
  $('#search-clear').addEventListener('click', () => {
    state.search = ''; $('#search-input').value = '';
    $('#search-clear').classList.add('hidden');
    renderCurrentView();
  });
  $('#sort-select').addEventListener('change', (e) => { state.sortBy = e.target.value; renderCurrentView(); });
  $('#btn-rescan').addEventListener('click', async () => { await loadLibrary(true); toast(`曲库已刷新：共 ${state.tracks.length} 首`); });

  $('#btn-play-all').addEventListener('click', () => { const list = getVisibleTracks(); if (list.length) playFromList(list, 0); });
  $('#btn-shuffle-all').addEventListener('click', async () => {
    const list = getVisibleTracks();
    if (!list.length) return;
    await persistSettings({ play_mode: 'shuffle' });
    updateModeButton();
    playFromList(list, Math.floor(Math.random() * list.length));
  });

  $('#btn-play').addEventListener('click', togglePlay);
  $('#btn-prev').addEventListener('click', playPrev);
  $('#btn-next').addEventListener('click', () => playNext(true));
  $('#btn-mode').addEventListener('click', cyclePlayMode);
  $('#bar-fav').addEventListener('click', () => toggleFavorite(state.currentTrack?.id));
  $('#btn-desktop-lrc').addEventListener('click', toggleDesktopLyrics);
  $('#btn-overlay-desktop-lrc').addEventListener('click', toggleDesktopLyrics);
  $('#btn-unlock-desk-lrc').addEventListener('click', () => {
    invoke('set_desktop_lyrics_locked', { locked: false });
    toast('✓ 桌面歌词已解锁，现在可以拖动位置');
  });

  $('#vol-slider').addEventListener('input', (e) => {
    const v = parseFloat(e.target.value);
    state.muted = false;
    invoke('audio_set_mute', { muted: false });
    invoke('audio_set_volume', { volume: v, persist: false });
    $('#btn-mute').textContent = v === 0 ? '🔇' : '🔊';
  });
  $('#vol-slider').addEventListener('change', (e) => {
    invoke('audio_set_volume', { volume: parseFloat(e.target.value), persist: true });
  });
  $('#btn-mute').addEventListener('click', () => {
    state.muted = !state.muted;
    invoke('audio_set_mute', { muted: state.muted });
    $('#btn-mute').textContent = state.muted ? '🔇' : '🔊';
  });

  function toggleLyricsOverlay(force) {
    const ov = $('#lyrics-overlay');
    const willOpen = force !== undefined ? force : ov.classList.contains('hidden');
    ov.classList.toggle('hidden', !willOpen);
    if (willOpen) syncLyricsToTime(state.currentTime, true);
  }
  $('#btn-open-lyrics').addEventListener('click', () => toggleLyricsOverlay());
  $('#btn-open-lyrics-bar').addEventListener('click', () => toggleLyricsOverlay());
  $('#bar-live-lyric').addEventListener('click', () => toggleLyricsOverlay(true));
  $('#btn-close-lyrics').addEventListener('click', () => toggleLyricsOverlay(false));
  $('#btn-theme-pop').addEventListener('click', (e) => {
    e.stopPropagation();
    $('#theme-popover').classList.toggle('hidden');
  });
  $('#theme-popover').addEventListener('click', (e) => e.stopPropagation());
  $('#btn-queue').addEventListener('click', () => $('#queue-drawer').classList.toggle('hidden'));
  $('#btn-close-queue').addEventListener('click', () => $('#queue-drawer').classList.add('hidden'));

  $$('.offset-btn').forEach(btn => btn.addEventListener('click', () => nudgeOffset(parseInt(btn.dataset.delta, 10))));
  $('#offset-val').addEventListener('click', () => nudgeOffset(0, true));

  $('#btn-lrc-switch-bar').addEventListener('click', () => openLyricModal(state.currentTrack));
  $('#btn-overlay-search-lrc').addEventListener('click', () => openLyricModal(state.currentTrack));
  $('#btn-overlay-edit-meta').addEventListener('click', () => openEditTrackModal(state.currentTrack));
  $('#btn-close-edit-modal').addEventListener('click', () => $('#edit-track-modal').classList.add('hidden'));
  $('#btn-cancel-edit-track').addEventListener('click', () => $('#edit-track-modal').classList.add('hidden'));
  $('#btn-save-edit-track').addEventListener('click', saveEditTrackModal);
  $('#btn-pick-edit-cover').addEventListener('click', () => $('#edit-cover-file').click());
  $('#edit-cover-file').addEventListener('change', (e) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      state.editingCoverBase64 = String(reader.result || '');
      $('#edit-cover-preview').src = state.editingCoverBase64;
    };
    reader.readAsDataURL(file);
  });
  $('#btn-close-lrc-modal').addEventListener('click', () => $('#lrc-modal').classList.add('hidden'));
  $('#btn-lrc-research').addEventListener('click', runLyricSearch);
  $('#btn-shortcuts').addEventListener('click', () => $('#shortcuts-modal').classList.remove('hidden'));
  $('#btn-close-shortcuts').addEventListener('click', () => $('#shortcuts-modal').classList.add('hidden'));
  $('#btn-open-about').addEventListener('click', () => $('#about-modal').classList.remove('hidden'));
  $('#btn-close-about-modal').addEventListener('click', () => $('#about-modal').classList.add('hidden'));
  $('#btn-about-ok').addEventListener('click', () => $('#about-modal').classList.add('hidden'));
  $$('[data-open-url]').forEach(btn => btn.addEventListener('click', () => {
    const url = btn.dataset.openUrl;
    if (url) invoke('open_in_system_browser', { url }).catch(() => {});
  }));

  // Close Confirmation Modal
  $('#btn-close-modal-cancel').addEventListener('click', () => $('#close-modal').classList.add('hidden'));
  $('#btn-confirm-tray').addEventListener('click', () => {
    const rem = $('#close-remember-check').checked;
    $('#close-modal').classList.add('hidden');
    if (rem) state.userData.settings.close_behavior = 'tray';
    invoke('confirm_close_action', { action: 'tray', remember: rem });
  });
  $('#btn-confirm-exit').addEventListener('click', () => {
    const rem = $('#close-remember-check').checked;
    invoke('confirm_close_action', { action: 'exit', remember: rem });
  });

  // External Sites Download Directory & Form
  async function chooseAndSaveDownloadDir() {
    const init = state.userData.settings?.download_dir || '';
    const chosen = await invoke('pick_folder', { initialDir: init });
    if (!chosen) return;
    try {
      const saved = await invoke('set_download_dir', { dir: chosen });
      state.userData.settings.download_dir = saved;
      await loadLibrary(false);
      toast(`📂 下载目录已设为：${saved}`);
    } catch (err) {
      toast('设置下载目录失败：' + err);
    }
  }
  $('#btn-pick-dl-dir').addEventListener('click', chooseAndSaveDownloadDir);
  $('#btn-open-dl-dir').addEventListener('click', () => {
    const dir = state.userData.settings?.download_dir;
    if (dir) invoke('open_folder_in_explorer', { dir }).catch(err => toast('打开失败：' + err));
  });
  $('#btn-set-pick-dl-dir').addEventListener('click', chooseAndSaveDownloadDir);
  $('#btn-set-save-dl-dir').addEventListener('click', async () => {
    const dir = ($('#set-download-dir').value || '').trim();
    if (!dir) return toast('请输入有效的下载保存路径');
    try {
      const saved = await invoke('set_download_dir', { dir });
      state.userData.settings.download_dir = saved;
      await loadLibrary(false);
      toast(`📂 下载目录已保存：${saved}`);
    } catch (err) {
      toast('保存失败：' + err);
    }
  });
  $('#btn-set-open-dl-dir').addEventListener('click', () => {
    const dir = ($('#set-download-dir').value || state.userData.settings?.download_dir || '').trim();
    if (dir) invoke('open_folder_in_explorer', { dir }).catch(err => toast('打开失败：' + err));
  });
  $('#btn-add-music-dir').addEventListener('click', async () => {
    const chosen = await invoke('pick_folder', { initialDir: state.userData.music_dirs?.[0] || '' });
    if (!chosen) return;
    const cur = $('#set-music-dirs').value.split(/\r?\n/).map(s => s.trim()).filter(Boolean);
    if (!cur.some(d => d.toLowerCase() === chosen.toLowerCase())) cur.push(chosen);
    $('#set-music-dirs').value = cur.join('\n');
    await invoke('update_music_dirs', { dirs: cur });
    await loadLibrary(false);
    toast(`✓ 已添加音乐目录，共扫描到 ${state.tracks.length} 首歌曲`);
  });

  // External Sites Form
  $('#btn-add-site-toggle').addEventListener('click', () => {
    state.editingSiteId = null;
    $('#site-name-in').value = '';
    $('#site-url-in').value = '';
    $('#site-note-in').value = '';
    $('#add-site-form').classList.toggle('hidden');
  });
  $('#btn-cancel-site').addEventListener('click', () => $('#add-site-form').classList.add('hidden'));
  $('#btn-save-site').addEventListener('click', async () => {
    const name = $('#site-name-in').value.trim();
    const url = $('#site-url-in').value.trim();
    const note = $('#site-note-in').value.trim();
    if (!name || !url) return toast('请填写网站名称和网址');
    const action = state.editingSiteId ? 'update' : 'add';
    state.sites = await invoke('manage_sites', {
      action,
      site: { id: state.editingSiteId || '', name, url, note },
    });
    $('#add-site-form').classList.add('hidden');
    renderSitesView();
    toast(state.editingSiteId ? '已更新站点配置' : `已添加站点「${name}」`);
  });
  $('#btn-reset-sites').addEventListener('click', async () => {
    if (confirm('确定恢复为默认的 GD音乐台 和 FLAC Downloader 两个站点吗？')) {
      state.sites = await invoke('manage_sites', { action: 'reset' });
      renderSitesView();
      toast('已恢复默认外站列表');
    }
  });

  // Frameless Window Controls (Main topbar + Fullscreen overlay topbar)
  async function handleToggleMax() {
    const isMax = await invoke('window_toggle_maximize');
    const txt = isMax ? '❐' : '□';
    if ($('#btn-win-max')) $('#btn-win-max').textContent = txt;
    if ($('#btn-ov-max')) $('#btn-ov-max').textContent = txt;
  }
  $('#btn-win-min').addEventListener('click', () => invoke('window_minimize'));
  $('#btn-win-max').addEventListener('click', handleToggleMax);
  $('#btn-win-close').addEventListener('click', () => invoke('window_close_request'));
  $('#btn-ov-min').addEventListener('click', () => invoke('window_minimize'));
  $('#btn-ov-max').addEventListener('click', handleToggleMax);
  $('#btn-ov-close').addEventListener('click', () => invoke('window_close_request'));
  $('#app-topbar').addEventListener('dblclick', (e) => {
    if (e.target === $('#app-topbar')) handleToggleMax();
  });

  // Manual Karaoke Lyric Color Pickers in Settings
  async function onCustomLyricColorChange(persist) {
    const played = $('#set-lrc-played').value;
    const unplayed = $('#set-lrc-unplayed').value;
    const karaoke = $('#set-lrc-karaoke').checked;
    if (persist) {
      await saveLyricsStyle('custom', played, unplayed, karaoke);
      toast('🎨 已保存自定义歌词进度配色');
    } else {
      state.userData.settings.lyrics_theme = 'custom';
      state.userData.settings.lyrics_played_color = played;
      state.userData.settings.lyrics_unplayed_color = unplayed;
      state.userData.settings.lyrics_karaoke = karaoke;
      applyLyricsStyle();
      pushDesktopLyricsNow(true);
    }
  }
  $('#set-lrc-played').addEventListener('input', () => onCustomLyricColorChange(false));
  $('#set-lrc-played').addEventListener('change', () => onCustomLyricColorChange(true));
  $('#set-lrc-unplayed').addEventListener('input', () => onCustomLyricColorChange(false));
  $('#set-lrc-unplayed').addEventListener('change', () => onCustomLyricColorChange(true));
  $('#set-lrc-karaoke').addEventListener('change', async (e) => {
    const s = state.userData.settings;
    await saveLyricsStyle(
      s.lyrics_theme || 'coral',
      s.lyrics_played_color || '#ff4d5a',
      s.lyrics_unplayed_color || '#f1f5f9',
      e.target.checked,
    );
    toast(e.target.checked ? '✨ 已开启进度走色卡拉OK歌词' : '已切换为经典整句高亮歌词');
  });

  // Settings Bindings
  $('#set-device-select').addEventListener('change', async (e) => {
    const dev = e.target.value;
    await invoke('audio_set_device', { deviceName: dev });
    state.userData.settings.output_device = dev;
    state.activeDevice = dev || '系统默认 WASAPI 设备';
    $('#view-subtitle').textContent = `当前输出设备：${state.activeDevice}`;
    toast(`🎧 输出设备已切换为：${state.activeDevice}`);
  });
  $('#btn-refresh-devices').addEventListener('click', async () => {
    state.devices = await invoke('audio_list_devices');
    renderSettingsView();
    toast(`已检测到 ${state.devices.length} 个 WASAPI 音频设备`);
  });
  $$('input[name="close_behavior"]').forEach(r => r.addEventListener('change', async () => {
    if (r.checked) {
      await persistSettings({ close_behavior: r.value });
      toast('✓ 关闭按钮行为已更新');
    }
  }));
  $('#set-global-shortcuts').addEventListener('change', async (e) => {
    await persistSettings({ global_shortcuts: e.target.checked });
    toast(e.target.checked ? '✓ 已开启全局媒体快捷键' : '已关闭全局媒体快捷键');
  });
  $('#set-auto-organize').addEventListener('change', async (e) => {
    await persistSettings({ auto_organize_downloads: e.target.checked });
    toast('✓ 下载自动化设置已保存');
  });
  $('#set-rename-organize').addEventListener('change', async (e) => {
    await persistSettings({ rename_on_organize: e.target.checked });
    toast('✓ 重命名偏好已保存');
  });
  $('#btn-save-dirs').addEventListener('click', async () => {
    const dirs = $('#set-music-dirs').value.split(/\r?\n/).map(s => s.trim()).filter(Boolean);
    await invoke('update_music_dirs', { dirs });
    await loadLibrary(false);
    toast(`✓ 曲库目录已保存，扫描到 ${state.tracks.length} 首歌曲`);
  });

  // Organizer Runner
  $('#btn-run-organize').addEventListener('click', async () => {
    const btn = $('#btn-run-organize');
    btn.disabled = true;
    $('#org-progress-wrap').classList.remove('hidden');
    $('#org-result-log').classList.add('hidden');
    $('#org-progress-fill').style.width = '10%';
    $('#org-progress-text').textContent = '正在扫描曲库...';
    try {
      const res = await invoke('organize_library_now', { renameFiles: $('#org-rename-check').checked });
      await loadLibrary(false);
      renderOrganizerStats();
      const log = $('#org-result-log');
      log.classList.remove('hidden');
      if (res.scanned_todo === 0) {
        log.innerHTML = '✅ <b>曲库非常健康！</b>全部歌曲均已有完整标签、高清封面和本地精准歌词，无需修复。';
      } else {
        const rows = (res.details || []).map(d => d.error
          ? `❌ ${escapeHtml(d.orig)}: ${escapeHtml(d.error)}`
          : `✅ ${escapeHtml(d.orig)} → <b>${escapeHtml(d.final_name)}</b> ${d.dur_diff != null ? `(歌词时长差 Δ${d.dur_diff}s)` : ''}`
        ).join('<br/>');
        log.innerHTML = `<b>整理完毕：成功 ${res.fixed} 首，失败 ${res.failed} 首</b><br/><br/>${rows}`;
      }
      toast('曲库扫描与整理完成');
    } catch (e) {
      toast('整理失败：' + e);
    } finally {
      btn.disabled = false;
    }
  });

  document.addEventListener('click', () => {
    $('#context-menu').classList.add('hidden');
    $('#theme-popover').classList.add('hidden');
  });
  $$('.modal-backdrop').forEach(m => m.addEventListener('click', (e) => {
    if (e.target === m) m.classList.add('hidden');
  }));

  // In-App Keyboard Shortcuts
  document.addEventListener('keydown', (e) => {
    const tag = (e.target.tagName || '').toLowerCase();
    const typing = tag === 'input' || tag === 'textarea' || tag === 'select';
    if ((e.ctrlKey && e.key.toLowerCase() === 'k') || (!typing && e.key === '/')) {
      e.preventDefault();
      $('#search-input').focus();
      $('#search-input').select();
      return;
    }
    if (e.key === 'Escape') {
      $('#lrc-modal').classList.add('hidden');
      $('#edit-track-modal').classList.add('hidden');
      $('#about-modal').classList.add('hidden');
      $('#shortcuts-modal').classList.add('hidden');
      $('#close-modal').classList.add('hidden');
      $('#queue-drawer').classList.add('hidden');
      $('#context-menu').classList.add('hidden');
      toggleLyricsOverlay(false);
      return;
    }
    if (typing) return;
    if (e.code === 'Space') { e.preventDefault(); togglePlay(); }
    else if (e.ctrlKey && e.key === 'ArrowRight') { e.preventDefault(); playNext(true); }
    else if (e.ctrlKey && e.key === 'ArrowLeft') { e.preventDefault(); playPrev(); }
    else if (e.key === 'ArrowRight') { e.preventDefault(); invoke('audio_seek', { seconds: Math.min(state.duration, state.currentTime + 5) }); }
    else if (e.key === 'ArrowLeft') { e.preventDefault(); invoke('audio_seek', { seconds: Math.max(0, state.currentTime - 5) }); }
    else if (e.key === 'ArrowUp') {
      e.preventDefault();
      const nv = Math.min(1, parseFloat($('#vol-slider').value) + 0.05);
      $('#vol-slider').value = nv;
      invoke('audio_set_volume', { volume: nv, persist: true });
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      const nv = Math.max(0, parseFloat($('#vol-slider').value) - 0.05);
      $('#vol-slider').value = nv;
      invoke('audio_set_volume', { volume: nv, persist: true });
    } else if (e.key.toLowerCase() === 'm') { $('#btn-mute').click(); }
    else if (e.key.toLowerCase() === 'l') { toggleLyricsOverlay(); }
  });

  // Boot!
  loadLibrary(false).catch(err => toast('加载曲库失败：' + err));
})();
