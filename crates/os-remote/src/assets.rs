// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Embedded web assets for AQUILA Remote. No external files, fonts, scripts or network requests: one HTML page,
//! one stylesheet and one script work offline in Safari (iOS/iPadOS) and Chrome (Android/desktop).

pub const INDEX: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover, maximum-scale=1">
<meta name="theme-color" content="#14161b">
<title>AQUILA Remote</title>
<link rel="stylesheet" href="/app.css">
</head>
<body>
<main id="app">
  <header class="top">
    <div><div class="eyebrow">AQUILA REMOTE</div><h1 id="project">Not connected</h1></div>
    <div class="timebox"><span id="bpm">-- BPM</span><strong id="time">0.0</strong><span id="bars">1.1</span></div>
  </header>
  <section id="pair" class="card">
    <h2>Pair this device</h2>
    <p>Enter the pairing code shown on the desktop. The code works once and expires in five minutes.</p>
    <input id="code" inputmode="numeric" autocomplete="one-time-code" placeholder="6-digit code" maxlength="6">
    <input id="device" placeholder="Device name" maxlength="32">
    <button id="pairbtn" class="primary">Connect</button>
    <p id="pairerr" class="error"></p>
  </section>
  <section id="remote" hidden>
    <button id="listen" class="listen" hidden>Hear it on this device</button>
    <nav class="tabs" id="tabs">
      <button data-tab="transport" class="on">Transport</button>
      <button data-tab="recording">Record</button>
      <button data-tab="mixer">Mixer</button>
      <button data-tab="vocals">Vocals</button>
      <button data-tab="live" hidden>Live</button>
      <button data-tab="lyrics">Lyrics</button>
    </nav>
    <section id="tab-transport" class="tab">
      <div class="grid3">
        <button data-cmd="to_start" class="big">&#124;&lt;</button>
        <button data-cmd="play" class="big primary">Play</button>
        <button data-cmd="pause" class="big">Pause</button>
        <button data-cmd="stop" class="big">Stop</button>
        <button data-cmd="record" class="big rec">&#9679; Record</button>
        <button data-cmd="loop" class="big toggle" id="loopbtn">Loop</button>
        <button data-cmd="count_in" class="big toggle" id="countbtn">Count-in</button>
        <button data-cmd="metronome" class="big toggle" id="metronomebtn">Metronome</button>
        <button data-cmd="prev_marker" class="big">&#8249; Marker</button>
        <button data-cmd="next_marker" class="big">Marker &gt;</button>
      </div>
      <label class="row">Tempo <input id="bpminput" type="number" min="20" max="999" step="0.1"><button id="bpmset">Set</button></label>
    </section>
    <section id="tab-recording" class="tab" hidden>
      <button data-cmd="record" class="massive rec">&#9679; Record</button>
      <label class="row">Track <select id="targtrack"></select></label>
      <button id="armbtn" class="toggle">Arm record</button>
      <div class="meter"><div id="inputmeter"></div></div>
      <div class="row"><span>Peak</span><strong id="peak">-60.0 dB</strong><span id="clip" class="clip" hidden>CLIP</span></div>
      <div class="grid2">
        <label class="row">Input monitor <select id="monitorbtn"></select></label>
        <button data-cmd="record.keep" id="keepbtn">Keep take</button>
        <button data-cmd="record.again" id="againbtn">Record again</button>
        <button data-cmd="record.undo_take" id="undobtn">Undo last take</button>
        <button data-cmd="record.precount" id="precountbtn" class="toggle">Count-in</button>
        <button data-cmd="record.punch_in" id="punchinbtn" class="toggle">Punch in</button>
        <button data-cmd="record.punch_out" id="punchoutbtn" class="toggle">Punch out</button>
      </div>
      <div class="row"><span>Take</span><strong id="takenum">--</strong></div>
    </section>
    <section id="tab-mixer" class="tab" hidden>
      <div class="master"><span>Master</span><input id="mastervol" type="range" min="0" max="1" step="0.01"><strong id="masterdb">0.0 dB</strong></div>
      <div id="strips" class="strips"></div>
      <button data-cmd="select_track" id="seltrackbtn">Select next track</button>
    </section>
    <section id="tab-vocals" class="tab" hidden>
      <label class="row">Target track <select id="vocaltrack"></select></label>
      <div id="vocals" class="vocals"></div>
      <div id="vocalkey" class="vocal" hidden></div>
    </section>
    <section id="tab-live" class="tab" hidden>
      <p id="live-empty">Ask the operator to allow Live controls for this device.</p>
      <div class="grid2" data-grant="live.setlist">
        <button data-cmd="live.setlist_prev">Previous song</button>
        <button data-cmd="live.setlist_next">Next song</button>
      </div>
      <div class="grid2" data-grant="live.playback">
        <button data-cmd="live.play">Start backing</button>
        <button data-cmd="live.stop">Stop backing</button>
      </div>
      <div data-grant="live.lyrics">
        <p id="live-line"></p>
        <div class="grid2"><button id="live-prev">Previous line</button><button id="live-next">Next line</button></div>
      </div>
      <div id="live-mics"></div>
      <button data-grant="live.mute" data-cmd="live.mute_all" class="rec">Mute mics</button>
      <div class="grid2" data-grant="live.recording">
        <button data-cmd="live.record_start" class="rec">Start recording</button>
        <button data-cmd="live.record_stop">Stop recording</button>
      </div>
      <div class="grid4" data-grant="live.pads" id="live-pads"></div>
    </section>
    <section id="tab-lyrics" class="tab" hidden>
      <div class="row">
        <button id="lyricsize">Text size</button>
        <button id="teleprompter" class="toggle">Teleprompter</button>
        <button id="lyricup">&#9650;</button>
        <button id="lyricdown">&#9660;</button>
      </div>
      <div id="lyrics" class="lyrics"></div>
    </section>
  </section>
  <footer id="status">Pairing required</footer>
</main>
<script src="/app.js"></script>
</body>
</html>
"##;

pub const APP_CSS: &str = r##"*{box-sizing:border-box;-webkit-tap-highlight-color:transparent}
html,body{margin:0;min-height:100%;background:#14161b;color:#e9edf5;font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif}
body{padding:env(safe-area-inset-top) env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left)}
main{max-width:820px;margin:0 auto;padding:14px 14px 90px}
.top{display:flex;justify-content:space-between;align-items:flex-end;gap:12px;margin-bottom:12px}
.eyebrow{font-size:11px;letter-spacing:.14em;color:#8c97ad}
h1{font-size:22px;margin:3px 0 0;line-height:1.15;overflow-wrap:anywhere}
h2{font-size:17px;margin:0 0 8px}
.timebox{text-align:right;display:flex;flex-direction:column;font-variant-numeric:tabular-nums}
.timebox strong{font-size:28px;line-height:1}
.timebox span{font-size:12px;color:#9aa6bd}
.card{background:#1d2129;border:1px solid #2e3440;border-radius:14px;padding:16px;margin-bottom:12px}
input,select,button{font:inherit}
input,select{width:100%;background:#11141a;color:#e9edf5;border:1px solid #394152;border-radius:10px;padding:12px;margin:6px 0}
button{background:#2a303c;color:#e9edf5;border:1px solid #3a4354;border-radius:12px;padding:12px 14px;min-height:46px;font-weight:600;touch-action:manipulation}
button:active{transform:scale(.98);background:#394152}
button.primary{background:#3b82f6;border-color:#3b82f6;color:#fff}
button.rec{background:#7a1f24;border-color:#b8373f;color:#ffd9dc}
button.toggle.on{background:#1d4f3f;border-color:#2f9d7a;color:#d7fff0}
button.big{min-height:64px;font-size:16px}
button.listen{width:100%;margin-bottom:10px;min-height:56px}
button.listen.on{background:#3b82f6;border-color:#3b82f6;color:#fff}
button.massive{width:100%;min-height:120px;font-size:24px;margin-bottom:10px}
button:disabled{opacity:.45}
.error{color:#ff8f96;min-height:18px}
.tabs{display:flex;gap:6px;overflow-x:auto;padding-bottom:8px;margin-bottom:8px}
.tabs button{flex:1 0 auto;padding:10px 12px;min-height:42px;font-size:13px}
.tabs button.on{background:#3b82f6;border-color:#3b82f6}
[hidden]{display:none!important}
.grid4{display:grid;grid-template-columns:repeat(4,1fr);gap:8px;touch-action:none}
.tab{display:flex;flex-direction:column;gap:10px}
.grid2,.grid3{display:grid;gap:8px}
.grid2{grid-template-columns:1fr 1fr}
.grid3{grid-template-columns:repeat(3,1fr)}
.grid3>.big{min-height:58px}
@media (max-width:380px){.grid3{grid-template-columns:1fr 1fr}}
.row{display:flex;align-items:center;gap:8px;flex-wrap:wrap}
.row input[type=number]{width:100px;margin:0}
.row select{flex:1;margin:0}
.meter{height:18px;background:#11141a;border-radius:9px;overflow:hidden;border:1px solid #2e3440}
.meter div{height:100%;width:0;background:linear-gradient(90deg,#2f9d7a,#e2c044 75%,#e5484d)}
.clip{background:#e5484d;color:#fff;border-radius:5px;padding:2px 6px;font-size:12px}
.strips{display:flex;gap:8px;overflow-x:auto;padding-bottom:8px}
.strip{flex:0 0 112px;background:#1d2129;border:1px solid #2e3440;border-radius:12px;padding:10px;display:flex;flex-direction:column;gap:6px}
.strip.on{border-color:#3b82f6}
.strip .name{font-size:13px;font-weight:700;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.strip input[type=range]{margin:0;padding:0;height:30px}
.strip .btns{display:grid;grid-template-columns:1fr 1fr;gap:4px}
.strip .btns button{padding:6px;min-height:34px;font-size:12px}
.strip .btns button.on{background:#3b82f6}
.strip .btns button.armed{background:#7a1f24;border-color:#b8373f}
.vocals{display:flex;flex-direction:column;gap:10px}
.vocal{background:#1d2129;border:1px solid #2e3440;border-radius:12px;padding:12px}
.vocal.off{opacity:.58}
.vocal label{display:flex;justify-content:space-between;font-size:13px;margin-bottom:4px}
.vocal input[type=range]{margin:0;padding:0}
.vocal input[type=range]:disabled{opacity:.55}
.vocal .why{display:block;font-size:11px;color:#f0b35a;margin-top:5px;font-style:normal}
.vocal .why:empty{display:none}
.lyrics{font-size:20px;line-height:1.5;max-height:60vh;overflow-y:auto;padding:8px;background:#1d2129;border-radius:12px;border:1px solid #2e3440}
.lyrics .line{padding:6px 8px;border-radius:8px;color:#9aa6bd;transition:background .15s}
.lyrics .line.cur{color:#fff;background:#243b63;font-weight:700}
.lyrics .line.next{color:#c8d3e6}
.lyrics.big{font-size:28px}
.lyrics.huge{font-size:38px}
body.prompt #remote{display:block}
body.prompt .top,body.prompt .tabs,body.prompt #tab-live,body.prompt #tab-transport,body.prompt #tab-recording,body.prompt #tab-mixer,body.prompt #tab-vocals,body.prompt footer{display:none!important}
body.prompt #tab-lyrics{display:flex!important}
body.prompt #tab-lyrics .lyrics{max-height:none;height:calc(100vh - 140px);font-size:34px;border:0;background:transparent}
footer{position:fixed;left:0;right:0;bottom:0;padding:8px 14px calc(8px + env(safe-area-inset-bottom));font-size:12px;color:#9aa6bd;background:#101319ee;backdrop-filter:blur(8px);text-align:center}
@media (orientation:landscape) and (max-height:500px){main{max-width:100%;padding:8px 16px 60px}.top{margin-bottom:4px}h1{font-size:18px}.big{min-height:48px}.tabs{margin-bottom:2px}}
"##;

pub const APP_JS: &str = r##"(() => {
'use strict';
let token = sessionStorage.getItem('aquila_token') || '';
let state = {};
let lastId = 0;
let pending = new Set();
let lastSent = '';
let ws = 250;
let pollTimer = null, retry = 0, lastPair = '';
const $ = id => document.getElementById(id);
const els = {};
['project','bpm','time','bars','pair','remote','code','device','pairbtn','pairerr','tabs','status','targtrack','armbtn','inputmeter','peak','clip','takenum','mastervol','masterdb','strips','vocaltrack','vocals','lyrics','loopbtn','countbtn','metronomebtn','monitorbtn','precountbtn','punchinbtn','punchoutbtn','keepbtn','againbtn','undobtn','lyricsize','teleprompter','bpminput'].forEach(k => els[k] = $(k));

function say(t){ els.status.textContent = t; }
function show(on){
  els.pair.hidden = on;
  els.remote.hidden = !on;
}
async function api(path, opts={}){
  const headers = Object.assign({'Content-Type':'application/json'}, opts.headers || {});
  if(token) headers['Authorization'] = 'Bearer ' + token;
  const r = await fetch(path, {method:opts.method||'GET', headers, body:opts.body, cache:'no-store'});
  const j = await r.json().catch(()=>({}));
  if(!r.ok) throw new Error(j.error || ('HTTP ' + r.status));
  return j;
}
function send(cmd, extra={}){
  if(!token) return;
  const id = (Date.now().toString(36)) + '-' + (++lastId).toString(36) + '-' + Math.random().toString(36).slice(2,8);
  if(pending.has(cmd + ':' + (extra.track ?? '')) && cmd !== 'live.release') return;
  pending.add(cmd + ':' + (extra.track ?? ''));
  lastSent = id;
  return api('/api/command', {method:'POST', body: JSON.stringify(Object.assign({id, cmd}, extra))})
    .catch(e => { if(/401/.test(e.message)) disconnect(); say('Command failed: ' + e.message); })
    .finally(() => pending.delete(cmd + ':' + (extra.track ?? '')));
}
async function pair(){
  const code = els.code.value.trim(), device = els.device.value.trim() || 'Phone';
  els.pairerr.textContent = '';
  try{
    let j = await api('/api/pair', {method:'POST', body: JSON.stringify({code, device})});
    if(j.status === 'pending' && j.request){
      const id = j.request;
      els.pairerr.textContent = 'Waiting for confirmation on the computer…';
      say('Waiting for the desktop to confirm this device…');
      for(let i = 0; i < 300 && !j.token; i++){
        await new Promise(r => setTimeout(r, 1000));
        j = await api('/api/pair/status?id=' + encodeURIComponent(id));
      }
      if(!j.token) throw new Error('pairing was not confirmed on the computer');
    }
    if(!j.token) throw new Error('pairing was not confirmed on the computer');
    token = j.token; sessionStorage.setItem('aquila_token', token);
    lastPair = code; show(true); say('Connected'); connect();
  }catch(e){ els.pairerr.textContent = e.message; }
}
// The mix, out of this device: what comes in is played one piece after the other, a fifth of a second behind.
let hear = null;
const ear = document.getElementById('listen');
function drawEar(){ ear.classList.toggle('on', !!hear); ear.textContent = hear ? 'Playing here · tap to stop' : 'Hear it on this device'; }
function deaf(){ if(!hear) return; const h = hear; hear = null; h.stop.abort(); h.ctx.close(); drawEar(); }
async function listen(){
  if(hear) return deaf();
  const AC = window.AudioContext || window.webkitAudioContext;
  if(!AC) return say('This browser cannot play it');
  // Also with the switch of an iPhone on silent: it is a loudspeaker now.
  if(navigator.audioSession) navigator.audioSession.type = 'playback';
  const me = hear = {ctx: new AC(), stop: new AbortController(), next: 0};
  me.ctx.resume(); drawEar();
  while(hear === me){
    try{
      const r = await fetch('/api/listen', {headers: {'Authorization': 'Bearer ' + token}, cache: 'no-store', signal: me.stop.signal});
      if(!r.ok){ const j = await r.json().catch(() => ({})); say(j.error || ('HTTP ' + r.status)); return deaf(); }
      const rate = Number(r.headers.get('X-Rate')) || 48000, from = r.body.getReader();
      let rest = new Uint8Array(0);
      for(;;){
        const {value, done} = await from.read();
        if(done || hear !== me) break;
        let b = value;
        if(rest.length){ b = new Uint8Array(rest.length + value.length); b.set(rest); b.set(value, rest.length); }
        const n = b.length >> 2; rest = b.slice(n << 2);
        const t = me.ctx.currentTime;
        if(!n || me.next > t + 0.8) continue;
        if(me.next < t + 0.02) me.next = t + 0.2;
        const v = new DataView(b.buffer, b.byteOffset, n << 2), piece = me.ctx.createBuffer(2, n, rate);
        const l = piece.getChannelData(0), q = piece.getChannelData(1);
        for(let i = 0; i < n; i++){ l[i] = v.getInt16(i * 4, true) / 32768; q[i] = v.getInt16(i * 4 + 2, true) / 32768; }
        const s = me.ctx.createBufferSource(); s.buffer = piece; s.connect(me.ctx.destination); s.start(me.next); me.next += n / rate;
      }
    }catch(e){ if(hear !== me) return; }
    await new Promise(r => setTimeout(r, 400));
  }
}
ear.onclick = listen;
function disconnect(){ deaf(); token=''; sessionStorage.removeItem('aquila_token'); show(false); say('Pairing required'); if(pollTimer) clearTimeout(pollTimer); }

function fmt(v){ return (v||0).toFixed(1); }
function liveButton(parent,label,cmd,track,value){
  const button = document.createElement('button');
  button.textContent = label;
  button.onclick = () => send(cmd,{track,value});
  parent.appendChild(button);
  return button;
}
const micRows = document.getElementById('live-mics');
for(let track=1;track<=4;track++){
  const row = document.createElement('div'); row.className='row';
  for(const [label,cmd,value,grant] of [
      ['−','mic_level',-1,'levels'],['+','mic_level',1,'levels'],
      ['Mute','mic_mute',0,'mute'],['FX','effect_bypass',0,'effects']]){
    liveButton(row,'Mic '+track+' '+label,'live.'+cmd,track,value).dataset.grant='live.'+grant;
  }
  micRows.appendChild(row);
}
const padGrid=document.getElementById('live-pads');
for(let track=1;track<=16;track++){
  const button=liveButton(padGrid,'Pad '+track,'live.pad',track,1);
  button.onpointerdown = e => {
    button.setPointerCapture(e.pointerId);
    button.downRequest=send('live.pad',{track});
  };
  button.onlostpointercapture = async () => { await button.downRequest; send('live.release',{track}); };
  button.onclick = e => { if (e.detail === 0) send('live.pad',{track}); };
}
document.getElementById('live-prev').onclick=()=>send('live.lyrics',{value:-1});
document.getElementById('live-next').onclick=()=>send('live.lyrics',{value:1});
function updateLive(s){
  const active = Array.isArray(s.live_permissions);
  const tab = document.querySelector('[data-tab="live"]');
  if (active) document.body.classList.remove('prompt');
  if (tab.hidden === active) {
    document.querySelectorAll('[data-tab]').forEach(b=>b.hidden=(b===tab)!==active);
    document.querySelector(active?'[data-tab="live"]':'[data-tab="transport"]').click();
  }
  if(!active) return;
  document.querySelectorAll('[data-grant]').forEach(el=>el.hidden=!s.live_permissions.includes(el.dataset.grant));
  document.getElementById('live-empty').hidden = s.live_permissions.length > 0;
  document.getElementById('live-line').textContent = s.lyrics?.[s.lyric_line]?.text || '';
}
function update(s){
  state = s || {};
  updateLive(state);
  ear.hidden = !state.can_listen;
  if(ear.hidden && hear){ deaf(); if(state.microphone) say('A microphone is open on the computer: this device stays silent, so that nothing echoes'); }
  els.project.textContent = state.project || 'Untitled';
  els.bpm.textContent = fmt(state.bpm) + ' BPM';
  els.time.textContent = fmt(state.time) + ' s';
  els.bars.textContent = state.bars || '1.1';
  els.bpminput.value = state.bpm ? Number(state.bpm).toFixed(1) : '';
  for(const [id, k] of [['loopbtn','loop'],['countbtn','count_in'],['metronomebtn','metronome'],['precountbtn','precount']]){
    els[id].classList.toggle('on', !!state[k]);
  }
  // Recording screen
  const lvl = typeof state.level === 'number' ? state.level : null;
  els.inputmeter.style.width = lvl == null ? '0%' : Math.max(0, Math.min(100, lvl * 100)) + '%';
  els.peak.textContent = typeof state.peak_db === 'number' ? fmt(state.peak_db) + ' dB' : 'unavailable';
  els.clip.hidden = state.clipping !== true;
  els.takenum.textContent = state.take || '--';
  const sel = els.targtrack;
  if(sel.options.length !== (state.tracks||[]).length){
    sel.innerHTML = '';
    (state.tracks||[]).forEach(t => { const o=document.createElement('option'); o.value=t.row; o.textContent=(t.row+1)+'. '+t.name; sel.appendChild(o); });
  }
  if(document.activeElement !== sel) sel.value = state.selected_track ?? 0;
  const armed = (state.armed_tracks || []).includes(state.selected_track);
  els.armbtn.classList.toggle('on', armed);
  els.armbtn.textContent = armed ? 'Disarm record' : 'Arm record';
  els.armbtn.onclick = () => send('record.arm', {track: state.selected_track ?? 1, value: armed ? 0 : 1});
  // Input monitor follows the desktop's three modes; the audio-off modes stay distinct.
  if(els.monitorbtn.options.length !== 3){
    ['Off','When armed','On'].forEach(label => { const o=document.createElement('option'); o.value=label; o.textContent=label; els.monitorbtn.appendChild(o); });
  }
  if(document.activeElement !== els.monitorbtn) els.monitorbtn.value = state.monitor_mode || 'Off';
  els.monitorbtn.classList.toggle('on', !!state.monitor);
  els.monitorbtn.onchange = () => send('record.monitor', {track: state.selected_track ?? 1, value: ['Off','When armed','On'].indexOf(els.monitorbtn.value)});
  // Commands with no desktop action are disabled with the reason instead of pretending.
  for(const [id, cmd] of [['keepbtn','record.keep'],['punchinbtn','record.punch_in'],['punchoutbtn','record.punch_out']]){
    const why = (state.unavailable || {})[cmd] || '';
    els[id].disabled = !!why;
    els[id].title = why;
  }
  els.againbtn.disabled = !!state.recording || !!state.saving;
  els.againbtn.title = els.againbtn.disabled ? 'Stop the take first' : 'Record again from where the last take started';
  els.undobtn.disabled = !!state.recording || !!state.saving;
  const ack = state.ack;
  if(ack && ack.id === lastSent){
    say(ack.ok ? (ack.message || 'Done') : ('Not done: ' + (ack.message || 'refused')));
  }
  // Mixer screen
  els.mastervol.value = state.master ?? 0.8;
  els.masterdb.textContent = (state.master_db ?? 0).toFixed(1) + ' dB';
  const strips = els.strips;
  const tracks = state.tracks || [];
  if(strips.children.length !== tracks.length){
    strips.innerHTML = '';
    tracks.forEach(t => {
      const d = document.createElement('div'); d.className='strip';
      d.innerHTML = `<div class="name"></div><input type="range" min="0" max="1.5" step="0.01"><div class="btns"><button data-a="mute">M</button><button data-a="solo">S</button><button data-a="arm">Rec</button><button data-a="sel">Sel</button></div>`;
      strips.appendChild(d);
    });
  }
  tracks.forEach((t, i) => {
    const d = strips.children[i]; if(!d) return;
    d.classList.toggle('on', state.selected_track === t.row);
    d.querySelector('.name').textContent = (t.row+1) + '. ' + t.name;
    const f = d.querySelector('input');
    if(document.activeElement !== f) f.value = t.volume ?? 0.8;
    f.oninput = () => send('mixer.volume', {track:t.row, value: parseFloat(f.value)});
    const b = a => d.querySelector('[data-a="'+a+'"]');
    b('mute').classList.toggle('on', !t.enabled);
    b('solo').classList.toggle('on', !!t.solo);
    b('arm').classList.toggle('armed', !!t.armed);
    b('mute').onclick = () => send('mixer.mute', {track:t.row});
    b('solo').onclick = () => send('mixer.solo', {track:t.row});
    b('arm').onclick = () => send('record.arm', {track: t.row, value: (state.armed_tracks || []).includes(t.row) ? 0 : 1});
    b('sel').onclick = () => send('select_track', {track:t.row});
  });
  // Vocals
  const voc = state.vocals || {};
  const unavailable = voc.unavailable || {};
  const vocTrack = els.vocaltrack;
  const vocTracks = state.tracks || [];
  if(vocTrack && (vocTrack.options.length !== vocTracks.length || (vocTracks[0] && vocTrack.options[0].dataset.row !== String(vocTracks[0].row)))){
    vocTrack.innerHTML = '';
    vocTracks.forEach(t => { const o=document.createElement('option'); o.value=t.row; o.dataset.row=String(t.row); o.textContent=(t.row+1)+'. '+t.name; vocTrack.appendChild(o); });
  }
  if(vocTrack && document.activeElement !== vocTrack) vocTrack.value = state.selected_track ?? 1;
  const rows = [['tune','Pitch correction',0,100],['retune','Retune speed',0,100],['humanize','Humanization',0,100],['reverb','Reverb',0,100],['delay','Delay',0,100],['compress','Compression',0,100],['denoise','Denoise',0,100]];
  if(els.vocals.children.length !== rows.length){
    els.vocals.innerHTML = '';
    rows.forEach(([k,label]) => {
      const d = document.createElement('div'); d.className='vocal';
      d.innerHTML = `<label><span>${label}</span><strong data-v></strong></label><input type="range" min="0" max="100" step="1"><em class="why"></em>`;
      d.querySelector('input').oninput = e => send('vocal.' + k, {value: parseFloat(e.target.value)});
      els.vocals.appendChild(d);
    });
  }
  rows.forEach(([k,label], i) => {
    const d = els.vocals.children[i]; if(!d) return;
    const why = unavailable[k] || '';
    const v = Math.round(voc[k] ?? 0);
    d.classList.toggle('off', !!why);
    d.querySelector('label span').textContent = label;
    d.querySelector('[data-v]').textContent = why ? '—' : v;
    d.querySelector('.why').textContent = why;
    d.querySelector('.why').title = why;
    const f = d.querySelector('input');
    f.disabled = !!why;
    f.title = why;
    if(document.activeElement !== f) f.value = v;
  });
  const vkey = document.getElementById('vocalkey');
  if(voc.key || voc.scale){ vkey.hidden = false; vkey.textContent = 'Key: ' + (voc.key||'C') + '  Scale: ' + (voc.scale||'Major') + '  (change in AQUILA Vocal Studio)'; }
  else { vkey.hidden = true; }
  // Lyrics
  const lines = state.lyrics || [];
  const cur = state.lyric_line ?? -1;
  if(els.lyrics.children.length !== lines.length || els.lyrics.dataset.cur !== String(cur)){
    els.lyrics.dataset.cur = String(cur);
    els.lyrics.innerHTML = '';
    lines.forEach((l, i) => {
      const d=document.createElement('div'); d.className='line' + (i===cur?' cur':(i===cur+1?' next':''));
      d.textContent = l.text || ''; d.dataset.i = i; els.lyrics.appendChild(d);
    });
    const c = els.lyrics.querySelector('.cur'); if(c) c.scrollIntoView({block:'center', behavior:'smooth'});
  }
}
function connect(){
  if(!token) return;
  if(pollTimer) clearTimeout(pollTimer);
  const tick = async () => {
    if(!token) return;
    try{
      const s = await api('/api/state');
      retry = 0; ws = 250; show(true); say('Connected · ' + (state.devices ? state.devices.length : 1) + ' device(s)');
      update(s);
    }catch(e){
      if(e.message === 'pair first' || /401/.test(e.message)){ disconnect(); return; }
      retry++; ws = Math.min(2000, 250 + retry * 250); say('Reconnecting…');
    }
    pollTimer = setTimeout(tick, ws);
  };
  tick();
}
// Wiring
els.pairbtn.onclick = pair;
els.code.addEventListener('keydown', e => { if(e.key === 'Enter') pair(); });
els.tabs.onclick = e => {
  const b = e.target.closest('button[data-tab]'); if(!b) return;
  document.querySelectorAll('#tabs button').forEach(x => x.classList.toggle('on', x === b));
  document.querySelectorAll('.tab').forEach(x => x.hidden = (x.id !== 'tab-' + b.dataset.tab));
  document.body.classList.remove('prompt');
};
document.querySelectorAll('[data-cmd]').forEach(b => b.onclick = () => {
  if(b.dataset.cmd === 'select_track') send('select_track', {value: ((state.selected_track ?? 0) + 1)});
  else send(b.dataset.cmd);
});
els.bpmset.onclick = () => { const v = parseFloat(els.bpminput.value); if(v >= 20 && v <= 999) send('set_bpm', {value:v}); };
els.mastervol.oninput = () => send('mixer.master', {value: parseFloat(els.mastervol.value)});
els.targtrack.onchange = () => { const row = parseInt(els.targtrack.value, 10); if(row > 0) send('select_track', {track: row}); };
els.vocaltrack.onchange = () => { const row = parseInt(els.vocaltrack.value, 10); if(row > 0) send('select_track', {track: row}); };
els.lyricsize.onclick = () => {
  const l = els.lyrics; const next = l.classList.contains('huge') ? '' : (l.classList.contains('big') ? 'huge' : 'big');
  l.classList.remove('big','huge'); if(next) l.classList.add(next);
  send('lyrics.size', {value: next==='huge'?2:(next==='big'?1:0)});
};
els.teleprompter.onclick = () => { document.body.classList.toggle('prompt'); els.teleprompter.classList.toggle('on'); };
els.lyricup.onclick = () => els.lyrics.scrollBy({top:-120, behavior:'smooth'});
els.lyricdown.onclick = () => els.lyrics.scrollBy({top:120, behavior:'smooth'});
window.addEventListener('resize', () => {});
document.addEventListener('visibilitychange', () => { if(!document.hidden && token && !pollTimer) connect(); });
show(false);
if(token){ show(true); say('Reconnecting…'); connect(); }
})();
"##;
