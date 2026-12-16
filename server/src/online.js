"use strict";
(() => {
    document.body.insertAdjacentHTML("beforeend", `
    <style>
      #rankbar, .ranked { color:#e3f7ff; font:15px monospace; background:#081827; border:1px solid #26506a }
      #rankbar { position:fixed; top:18px; left:50%; transform:translateX(-50%); display:flex; align-items:center; gap:8px; padding:5px }
      #rankbar.finish { top:calc(50vh + 193px); width:min(548px,96vw); box-sizing:border-box; padding:10px 14px; justify-content:space-between; border-top:3px solid #40ffcb }
      #rankbar.finish #scores { margin-left:auto; white-space:nowrap }
      #verdict strong { display:block; color:#ffd346; font-size:21px; margin-bottom:4px }
      #verdict small { font-size:13px; color:#c5deef }
      #guest { max-width:21vw; overflow:hidden; white-space:nowrap; text-overflow:ellipsis }
      #rankbar[hidden], #rankbar [hidden] { display:none }
      #rankbar button, .ranked button, .ranked input { font:inherit; color:inherit; background:#12324a; padding:9px 14px; border:1px solid #296584 }
      #rankbar button, .ranked button { cursor:pointer }
      .ranked button:hover, #rankbar button:hover { border-color:#40ffcb }
      .ranked { width:min(640px,85vw); padding:26px; border-top:4px solid #38fabe }
      .ranked::backdrop { background:#030c19dd }
      .ranked h2 { margin:8px 0 18px; font-weight:normal; font-size:26px }
      .ranked p { color:#a8c4d7; line-height:1.55 }
      .ranked .mint, #rankbar #scores, #verdict { color:#40ffcb }
      .ranked .primary { background:#40ffcb; color:#052538; font-weight:bold }
      .ranked footer { display:flex; gap:10px; align-items:center; margin-top:18px; flex-wrap:wrap }
      #rows { max-height:50vh; overflow:auto }
      #rows article { display:grid; grid-template-columns:48px 1fr 110px 90px; align-items:center; padding:8px; background:#0e2438; margin-bottom:4px }
      #rows article:first-child { color:#ffd346 }
      #rows article.mine { border-left:3px solid #40ffcb; background:#0e3942 }
      #verdict { font-size:14px; padding:0 6px; max-width:42vw }
      #profile { width:min(440px,85vw) }
      #profile input { width:90% }
      #guestError { color:#ffc466 }
      #rankbar button { white-space:nowrap }
      #catalog { max-height:55vh; overflow:auto }
      #catalog article { display:flex; gap:8px; align-items:center; padding:10px; background:#0e2438; margin:4px 0 }
      #catalog span { flex:1; overflow-wrap:anywhere }
      #catalog small { display:block; color:#a8c4d7; margin-top:6px }
      #rankbar #publish { color:#40ffcb }
      @media(max-width:900px) { #rankbar { font-size:12px } #rankbar button { padding:7px } }
    </style>
    <div id="rankbar" hidden>
      <button id="guest" title="Change guest name"></button>
      <span id="verdict" role="status"></span>
      <button id="scores">ONLINE RANKS</button>
      <button id="browse">COMMUNITY</button>
      <button id="publish" hidden>PUBLISH COURSE</button>
    </div>
    <dialog id="community" class="ranked">
      <div class="mint">COMMUNITY / VERIFIED COURSES</div>
      <h2>Choose a course</h2>
      <div id="catalog"></div>
      <p id="catalogStatus" role="status"></p>
      <footer><button id="back" class="primary">BACK</button><button id="reloadCourses">REFRESH</button></footer>
    </dialog>
    <dialog id="sharing" class="ranked">
      <div class="mint">COURSE EDITOR / LOCAL SAVE</div>
      <h2 id="courseName"></h2>
      <p id="publishInfo" role="status"></p>
      <footer><button id="confirmPublish" class="primary">VERIFY &amp; PUBLISH</button><button id="cancelPublish">BACK</button></footer>
    </dialog>
    <dialog id="profile" class="ranked" aria-labelledby="profileTitle">
      <form id="signup">
        <div class="mint">ICEBOUND &nbsp;/&nbsp; VERIFIED TIME TRIAL</div>
        <h2 id="profileTitle">Choose a guest name</h2>
        <input id="nickname" aria-label="Guest name" placeholder="Your public name" maxlength="20" required autocomplete="off">
        <p>Campaign runs are verified on this server. Your name, best times and best replays are public. Custom courses stay local unless you publish them.</p>
        <div id="guestError" role="alert"></div>
        <footer><button class="primary">SKATE ONLINE</button><button id="local" type="button">LOCAL ONLY</button></footer>
      </form>
    </dialog>
    <dialog id="standings" class="ranked" aria-labelledby="track">
      <div class="mint">ONLINE LEADERBOARD &nbsp;/&nbsp; VERIFIED BESTS</div>
      <h2 id="track"></h2>
      <div id="rows"></div>
      <p id="boardInfo" role="status"></p>
      <footer><button id="closeBoard" class="primary">BACK</button><button id="refresh">REFRESH</button></footer>
    </dialog>`);
    const $ = id => document.getElementById(id);
    const bar = $("rankbar"), profile = $("profile"), board = $("standings");
    const community = $("community"), sharing = $("sharing");
    let publication, openCourse;
    let name, course, screen, watch, submission, retry, revision = 0;
    let starting = true;
    async function request(path, body) {
        const response = await fetch("/api/" + path, {
            ...(body ? {method:"POST", headers:{"Content-Type":"application/json"}, body} : {}),
            signal:AbortSignal.timeout(25000),
        });
        if (!response.headers.get("content-type")?.includes("application/json")) {
            throw new Error(`Server returned ${response.status}`);
        }
        const result = await response.json();
        if (!response.ok) throw new Error(result.error || `Server returned ${response.status}`);
        return result;
    }

    function identify(value) {
        name = value;
        $("guest").textContent = name ? `GUEST / ${name}` : "JOIN ONLINE";
        $("nickname").value = name || "";
    }
    function editName() {
        profile.showModal();
        $("nickname").focus();
    }
    $("guest").onclick = editName;
    $("local").onclick = () => {
        identify(null);
        profile.close();
    };
    $("signup").onsubmit = async event => {
        event.preventDefault();
        const button = event.currentTarget.querySelector(".primary");
        button.disabled = true;
        try {
            const guest = await request("guest", JSON.stringify({name:$("nickname").value}));
            identify(guest.name);
            $("guestError").textContent = "";
            profile.close();
        } catch (error) {
            $("guestError").textContent = error.message;
        } finally { button.disabled = false; }
    };
    profile.onclose = () => canvas.focus();
    board.onclose = () => { revision++; canvas.focus(); };
    $("closeBoard").onclick = () => board.close();
    $("scores").onclick = showBoard;
    $("refresh").onclick = showBoard;

    community.onclose = () => { revision++; canvas.focus(); };
    sharing.onclose = () => canvas.focus();
    $("back").onclick = () => community.close();
    $("cancelPublish").onclick = () => sharing.close();
    $("browse").onclick = $("reloadCourses").onclick = browse;
    async function browse() {
        const current = ++revision;
        if (!community.open) community.showModal();
        const catalog = $("catalog"), status = $("catalogStatus");
        catalog.replaceChildren();
        status.textContent = "Loading courses...";
        try {
            const data = await request("courses");
            if (revision !== current) return;
            status.textContent = data.courses.length ? "Times are verified creator finishes." : "No courses yet. Save and finish one in My Maps.";
            for (const entry of data.courses) {
                const row = document.createElement("article");
                const label = document.createElement("span"), detail = document.createElement("small");
                label.textContent = entry.title;
                detail.textContent = `${entry.creator}  /  ${format(entry.ticks,data.hz)}`;
                label.append(detail);
                row.append(label);
                for (const edit of entry.mine && name ? [true,false] : [false]) {
                    const button = document.createElement("button");
                    button.textContent = edit ? "EDIT" : "PLAY";
                    if (!edit) button.className = "primary";
                    button.onclick = async () => {
                        status.textContent = "Loading course...";
                        try {
                            const map = await request("courses/" + encodeURIComponent(entry.id));
                            if (revision !== current) return;
                            openCourse = new TextEncoder().encode(JSON.stringify({map,edit}));
                            community.close();
                        } catch (error) { status.textContent = error.message; }
                    };
                    row.append(button);
                }
                catalog.append(row);
            }
        } catch (error) { status.textContent = error.message; }
    }

    function custom(map, recording, finished) {
        publication = recording ? {map, recording} : null;
        $("publish").hidden = !publication || !name;
        if (finished) {
            $("verdict").textContent = !name ? "Local finish" : publication ? "Course complete" : "Tab to edit, then save to publish";
        } else if (name) {
            $("courseName").textContent = map.name;
            showPublication();
        }
    }
    function showPublication() {
        if (publication) $("courseName").textContent = publication.map.name;
        $("publishInfo").textContent = publication
            ? "The server will replay your finish. If verified, everyone on this server can play your course and see your guest name. Publishing replaces your previous version."
            : "Saved locally. Press Tab to skate this layout. Finish through all gates to unlock publishing.";
        $("confirmPublish").hidden = !publication;
        if (!sharing.open) sharing.showModal();
    }
    $("publish").onclick = showPublication;
    $("confirmPublish").onclick = async () => {
        const active = publication, button = $("confirmPublish");
        button.disabled = true;
        $("publishInfo").textContent = "Verifying your finish...";
        try {
            const result = await request("courses", JSON.stringify(active));
            if (publication !== active) return;
            $("publishInfo").textContent = `Published in Community / Verified ${format(result.ticks,result.hz)}`;
            button.hidden = true;
        } catch (error) {
            if (publication === active) $("publishInfo").textContent = `Not published: ${error.message}`;
        } finally { button.disabled = false; }
    };

    function format(ticks,hz) {
        const ms = Math.round(ticks * 1000 / hz);
        return `${Math.floor(ms/60000)}:${String(Math.floor(ms/1000)%60).padStart(2,"0")}.${String(ms%1000).padStart(3,"0")}`;
    }
    async function showBoard() {
        const current = ++revision;
        if (!board.open) board.showModal();
        $("track").textContent = "Loading standings...";
        $("boardInfo").textContent = "";
        $("rows").replaceChildren();
        $("closeBoard").textContent = screen === 2 || screen === 4 ? "LOCAL TIMES" : "BACK";
        try {
            if (submission) await submission;
            const data = await request("boards/" + course);
            if (revision !== current) return;
            $("track").textContent = data.name;
            $("boardInfo").textContent = data.rows.length
                ? "Top 100  /  One verified best per guest  /  120 Hz"
                : "No verified runs yet. Set the first time!";
            data.rows.forEach((entry, i) => {
                const row = document.createElement("article");
                if (entry.mine) row.className = "mine";
                for (const value of [`#${i+1}`, entry.name + (entry.mine ? " (YOU)" : ""), format(entry.ticks, data.hz)]) {
                    const label = document.createElement("span");
                    label.textContent = value;
                    row.append(label);
                }
                const button = document.createElement("button");
                button.textContent = "WATCH";
                button.onclick = async () => {
                    $("boardInfo").textContent = "Loading verified inputs...";
                    try {
                        const recording = await request("replays/" + entry.id);
                        if (revision !== current) return;
                        watch = new TextEncoder().encode(JSON.stringify({recording,name:entry.name,ticks:entry.ticks}));
                        board.close();
                    } catch (error) {
                        if (revision === current) $("boardInfo").textContent = error.message;
                    }
                };
                row.append(button);
                $("rows").append(row);
            });
        } catch (error) {
            if (revision === current) $("track").textContent = error.message;
        }
    }
    function submit(inputs) {
        if (!name) return;
        const verdict = $("verdict");
        verdict.textContent = "VERIFYING...";
        retry = null;
        const active = request("runs", inputs).then(result => {
            if (submission !== active) return;
            const rank = document.createElement("strong");
            rank.textContent = `WORLD RANK  #${result.rank} / ${result.players}`;
            const detail = document.createElement("small");
            const best = format(result.best, result.hz);
            detail.textContent = result.ticks > result.best
                ? `Best ${best}  /  This run would place #${result.run_rank}`
                : `VERIFIED  /  ${result.improved ? "NEW BEST" : "MATCHED BEST"}  /  ${best}`;
            verdict.replaceChildren(rank, detail);
        }).catch(error => {
            if (submission !== active) return;
            verdict.textContent = `Not ranked: ${error.message}`;
            retry = inputs;
        }).finally(() => { if (submission === active) submission = null; });
        submission = active;
    }
    const again = document.createElement("button");
    again.textContent = "RETRY UPLOAD";
    again.onclick = () => submit(retry);
    bar.append(again);
    function update(next, index) {
        if (starting) return -1;
        const id = index < 0 ? null : `summit-${String(index+1).padStart(2,"0")}`;
        if (screen !== next || course !== id) {
            screen = next;
            course = id;
            bar.hidden = !screen || (!course && screen > 2 && screen !== 5);
            bar.classList.toggle("finish",screen===3 || screen===5);
            $("browse").hidden = screen !== 1;
            $("publish").hidden = screen !== 5 || !publication || !name;
            $("guest").hidden = screen > 2;
            $("scores").hidden = !course;
            $("verdict").hidden = screen !== 3 && screen !== 5;
            if (screen === 0) $("verdict").textContent = "";
            if (course && name && (screen === 2 || screen === 4)) showBoard();
        }
        again.hidden = !retry || !name || !course;
        if (board.open || profile.open || community.open || sharing.open) return -1;
        if (openCourse) {
            const data = openCourse;
            openCourse = null;
            return data;
        }
        if (!watch) return 0;
        const data = watch;
        watch = null;
        return data;
    }
    window.iceRanked = {update, submit, custom};
    async function init() {
        identify(null);
        try { identify((await request("guest")).name); }
        catch (error) { $("guestError").textContent = error.message; }
        starting = false;
        if (!name) editName();
    }
    init();
})();
