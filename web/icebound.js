"use strict";
(() => {
    const loading = document.getElementById("loading");
    const notice = document.getElementById("notice");
    let dismiss;
    function warn(message, error) {
        console.warn(message, error);
        notice.textContent = message;
        clearTimeout(dismiss);
        dismiss = setTimeout(() => notice.textContent = "", 5500);
    }

    // Rust reads synchronously. Prime the file cache before starting the game.
    const files = new Map();
    let db, pending, latest;
    const encoder = new TextEncoder();
    const decoder = new TextDecoder();
    const bytes = (p, n) => new Uint8Array(wasm_memory.buffer, p, n);
    const text = (p, n) => decoder.decode(bytes(p, n));

    function openSaves() {
        return new Promise((resolve, reject) => {
            const open = indexedDB.open("icebound", 1);
            open.onupgradeneeded = () => open.result.createObjectStore("files");
            open.onerror = () => reject(open.error);
            open.onsuccess = () => {
                const tx = open.result.transaction("files", "readwrite");
                const cursor = tx.objectStore("files").openCursor();
                cursor.onsuccess = () => {
                    const row = cursor.result;
                    if (!row) return;
                    // Only the original wide-track campaign used these keys.
                    if (/^records\/gates\/summit-(0[1-9]|1\d|2[0-5])\.json$/.test(row.key)) {
                        row.delete();
                    } else {
                        files.set(row.key, row.value);
                    }
                    row.continue();
                };
                tx.onabort = () => reject(tx.error);
                tx.oncomplete = () => {
                    db = open.result;
                    resolve();
                };
            };
        });
    }

    function deliver(data) {
        if (!data) return 0;
        pending = data;
        return data.length;
    }

    function save(key, data) {
        if (key.startsWith("replays/")) {
            latest = {key, data};
            return true;
        }
        files.set(key, data);
        if (!db) return false;
        try {
            const tx = db.transaction("files", "readwrite");
            tx.onabort = () => warn("Save failed. This change is only in this tab.", tx.error);
            tx.objectStore("files").put(data, key);
            return true;
        } catch (error) {
            warn("Browser save unavailable. Changes are temporary.", error);
            return false;
        }
    }

    function downloadReplay() {
        if (!latest) return warn("Finish a course before downloading a replay.");
        const link = document.createElement("a");
        link.href = URL.createObjectURL(new Blob([latest.data], {type:"application/json"}));
        link.download = latest.key.split("/").pop();
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href), 30000);
    }

    let audio, master, wind, volume = 1;
    const sounds = [];
    function play(index, output, loop = false) {
        const source = audio.createBufferSource();
        source.buffer = sounds[index];
        source.loop = loop;
        source.connect(output);
        source.start();
    }
    function enableSound() {
        if (!sounds.length) return;
        if (!audio) {
            try {
                audio = new AudioContext();
                master = audio.createGain();
                master.gain.value = volume;
                master.connect(audio.destination);
                wind = audio.createGain();
                wind.gain.value = 0;
                wind.connect(master);
                play(sounds.length - 1, wind, true);
            } catch (error) {
                warn("Web Audio unavailable.", error);
                sounds.length = 0;
                return;
            }
        }
        if (audio.state === "suspended") audio.resume().catch(e => warn("Audio paused.", e));
    }

    let grabbing = false, paused = false;
    function grab(enabled) {
        grabbing = !!enabled;
        if (!grabbing) {
            if (document.pointerLockElement === canvas) document.exitPointerLock();
        } else if (!document.pointerLockElement) {
            if (!canvas.requestPointerLock) return warn("Mouse lock unavailable. Use A/D to turn.");
            canvas.requestPointerLock()?.catch(e => warn("Mouse unlocked. Click to capture or use A/D.", e));
        }
    }
    document.addEventListener("pointerlockchange", () => {
        if (grabbing && !document.pointerLockElement) paused = true;
        if (!grabbing && document.pointerLockElement === canvas) document.exitPointerLock();
    });
    canvas.addEventListener("mousedown", () => {
        canvas.focus();
        enableSound();
        if (grabbing && !document.pointerLockElement) grab(true);
    });
    const held = new Set();
    canvas.addEventListener("keydown", e => {
        enableSound();
        held.add(e.code);
        if (e.code === "F5" || (e.code === "KeyS" && (e.metaKey || e.ctrlKey))) e.preventDefault();
        if (e.code === "F6") {
            e.preventDefault();
            if (!e.repeat) downloadReplay();
        }
    });
    canvas.addEventListener("keyup", e => held.delete(e.code));
    window.addEventListener("blur", () => {
        for (const code of held) canvas.dispatchEvent(new KeyboardEvent("keyup", {code}));
        if (wind) wind.gain.setValueAtTime(0, audio.currentTime);
        if (grabbing) paused = true;
    });
    canvas.addEventListener("contextmenu", e => e.preventDefault());
    canvas.addEventListener("webglcontextlost", () => {
        loading.hidden = false;
        loading.textContent = "Graphics interrupted. Reload to restart Icebound.";
    });

    Object.assign(importObject.env, {
        ice_custom(p,n,hash,size,finished) {
            if (!window.iceRanked) return;
            const raw = text(p,n), map = JSON.parse(raw);
            const key = `validation/${map.id}`;
            if (finished) save(key, latest.data);
            const proof = files.get(key);
            const recording = proof && JSON.parse(decoder.decode(proof));
            const stored = files.get(`maps/${map.id}.json`);
            const saved = stored && JSON.stringify(JSON.parse(decoder.decode(stored))) === JSON.stringify(map);
            const matches = recording?.layout === text(hash,size) && recording?.map_id === map.id;
            window.iceRanked.custom(map, saved && matches ? recording : null, finished);
        },
        ice_submit() { window.iceRanked?.submit(latest.data); },
        ice_online(screen, p, n) {
            if (!window.iceRanked) return 0;
            const result = window.iceRanked.update(screen, n ? text(p, n) : null);
            if (typeof result === "number") return result;
            return deliver(result);
        },
        // -1 tells the game there is no ranking server (static or file builds).
        ice_board(p, n, refresh) {
            if (!window.iceRanked) return -1;
            return deliver(window.iceRanked.board(n ? text(p, n) : null, !!refresh));
        },
        ice_courses(refresh) {
            if (!window.iceRanked) return -1;
            return deliver(window.iceRanked.courses(!!refresh));
        },
        ice_replays() { return window.iceRanked ? deliver(window.iceRanked.replays()) : 0; },
        ice_compare(p, n) { window.iceRanked?.compare(JSON.parse(text(p, n))); },
        ice_now: () => Date.now(),
        ice_read(p, n, list) {
            const key = text(p, n);
            pending = list
                ? encoder.encode(JSON.stringify([...files.keys()].filter(k => k.startsWith(key + "/"))))
                : files.get(key);
            return pending?.length ?? -1;
        },
        ice_copy(p, n) { bytes(p, n).set(pending); pending = null; },
        ice_write: (p, n, data, size) => save(text(p, n), bytes(data, size).slice()),
        ice_sample(index, p, count, rate) {
            if (typeof AudioBuffer === "undefined") return;
            const buffer = new AudioBuffer({length:count, sampleRate:rate, numberOfChannels:1});
            buffer.copyToChannel(new Float32Array(wasm_memory.buffer, p, count), 0);
            sounds[index] = buffer;
        },
        ice_play(index) { if (master) play(index, master); },
        ice_volume(level) { volume = level; if (master) master.gain.value = level; },
        ice_wind(level) { if (wind) wind.gain.setTargetAtTime(level, audio.currentTime, 0.03); },
        ice_paused() { const value = paused; paused = false; return value; },
        ice_fullscreen: () => !!document.fullscreenElement,
        sapp_set_cursor_grab: grab,
        async sapp_set_fullscreen(enabled) {
            try {
                if (enabled) await document.documentElement.requestFullscreen();
                else if (document.fullscreenElement) await document.exitFullscreen();
            } catch (error) { warn("Fullscreen unavailable in this browser.", error); }
        },
    });

    async function start() {
        const response = await fetch("icebound.wasm");
        if (!response.ok) throw new Error(`WebAssembly download failed (${response.status})`);
        const [{instance}] = await Promise.all([
            response.arrayBuffer().then(data => WebAssembly.instantiate(data, importObject)),
            openSaves().catch(e => warn("Storage disabled. Progress will be temporary.", e)),
        ]);
        wasm_exports = instance.exports;
        wasm_memory = wasm_exports.memory;
        if (wasm_exports.crate_version() !== version) throw new Error("WebGL runtime mismatch");
        wasm_exports.main();
        canvas.focus();
        loading.hidden = true;
    }
    start().catch(error => {
        console.error(error);
        loading.textContent = "Icebound could not start. Enable WebGL and WebAssembly. " + error.message;
    });
})();
