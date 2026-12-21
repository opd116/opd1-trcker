<!--
  R227 (user, 2026-12-21, second round): a match from ANOTHER player's Recent matches opens as a small window over
  the profile drawer, laid out exactly like the Live match: the map box and the score on top, then one panel per team
  with the Live team strip and Live rows (party spine and portrait frame per group, portrait, name with the hidden-name
  rules, agent under it, rank), plus only the three things the user asked for: Kills, Deaths and Assists. The player
  whose profile it is stands out (a lighter row, the name and the portrait box in the owner colour, corner brackets
  around the box); a player also in the user's current live match has the name in its own colour; the user's own
  row, when they played, carries Live's own-row look (red edge, light red tint, `You`). Close (×, the backdrop, Escape) returns to the
  profile, which never left. The data is a stored match (`match_details`, a DB read; names follow the scoreboard's
  rules, R150), in its own slot so a scoreboard under the drawer keeps its own.
-->
<script lang="ts">
  import { onDestroy, tick, untrack } from "svelte";
  import { closeMatch, getMatchDetails } from "../../lib/api";
  import { assetUrl } from "../../lib/assets";
  import { DETAILS_RETRY_MS, DETAILS_TIMEOUT_MS, miniOpen, openMatch as boardSlot } from "../../lib/boot";
  import { emptyMatch } from "../../lib/details";
  import { RESULT_WORD_BIG, endMs, stamp } from "../../lib/historyv2";
  import { retryImg } from "../../lib/imgRetry";
  import { groupSpans, partyColor, plainName } from "../../lib/livev2";
  import { router } from "../../lib/router.svelte";
  import { agentName, isRankedTier, mapName } from "../../lib/meta";
  import { nameParts } from "../../lib/savedv2";
  import { live, meta, miniMatch, now } from "../../lib/stores";
  import { tierColor, tierName } from "../../lib/theme";
  import { tip } from "../../lib/tooltip.svelte";
  import type { MatchTeamView, Result, ScoreRow } from "../../lib/types";
  import { reportError } from "../../lib/uilog";
  import PlayerName from "../history/PlayerName.svelte";
  import Skel from "../Skel.svelte";

  let { matchId, focus, onclose }: { matchId: string; focus: string; onclose: () => void } = $props();

  // Opened once per mount: the drawer mounts a new window for another match.
  const id = untrack(() => matchId);
  const focusId = untrack(() => focus);
  miniOpen.id = id;
  miniMatch
    .open(id, (m) => getMatchDetails(m, focusId), { retryMs: DETAILS_RETRY_MS, timeoutMs: DETAILS_TIMEOUT_MS, settle: emptyMatch })
    .catch((err: unknown) => reportError("mini match", err));
  onDestroy(() => {
    miniOpen.id = null;
    miniMatch.close();
    // A scoreboard under the drawer: Rust's one open match goes back to it (a DB read), so its name pushes resume.
    const under = router.matchId;
    const underFocus = router.matchFocus;
    if (under !== null && underFocus !== null) {
      boardSlot.open(under, (m) => getMatchDetails(m, underFocus)).catch((err: unknown) => reportError("match", err));
    } else {
      closeMatch(id).catch((err: unknown) => reportError("mini match close", err));
    }
  });

  const view = $derived($miniMatch?.matchId === id ? $miniMatch : null);
  const teams = $derived(view?.teams ?? []);
  const noTeams = $derived(teams.length < 2);
  const us = $derived(teams[0] ?? null);
  const them = $derived(teams[1] ?? null);
  const result = $derived<Result | null>(noTeams ? null : (us?.result ?? null));
  const map = $derived(view && view.mapId ? mapName($meta, view.mapId) : null);
  const when = $derived.by(() => {
    if (!view || teams.length === 0) return "";
    const s = stamp(endMs(view), $now);
    return `${s.dayLabel} · ${s.hm}`;
  });
  const owner = $derived(teams.flatMap((t) => t.players).find((p) => p.isFocus) ?? null);
  const ownerName = $derived(owner ? nameParts(owner.name, $meta).name : "Player");

  /** Players of the user's current live match (the user aside): their names stand out here too. */
  const inLive = $derived(new Set(($live?.players ?? []).filter((c) => !c.isSelf).map((c) => c.puuid)));

  const RES_COLOR = { win: "var(--win)", loss: "var(--loss)", draw: "var(--text-dim)" } as const;
  const num = (n: number | null) => (n === null ? "—" : String(n));

  function teamLabel(i: number): string {
    if (noTeams) return "Players";
    if (i !== 0) return "Enemy team";
    if (view?.perspective === "self") return "Your team";
    return `${ownerName}'s team`;
  }
  const teamColor = (i: number) => (noTeams ? "var(--accent)" : i === 0 ? "var(--ally)" : "var(--enemy)");

  /** Live's party marks for one team, rows in display order. */
  function partyOf(rows: ScoreRow[]) {
    const spans = groupSpans(rows.map((r) => r.party));
    return rows.map((r, i) => {
      const span = r.party === null ? undefined : spans.find((s) => s.group === r.party);
      const through = spans.filter((s) => s.group !== r.party && s.first < i && i < s.last).map((s) => ({ color: partyColor(s.group), lane: s.lane }));
      const party =
        r.party === null || !span
          ? null
          : {
              color: partyColor(r.party),
              top: i > span.first,
              bottom: i < span.last,
              lane: span.lane,
              tip: `Queued together\n${rows
                .filter((o) => o.party === r.party)
                .map((o) => plainName(o.name, $meta))
                .join(", ")}`,
            };
      return { party, through };
    });
  }

  // ── focus and keys ──
  let box = $state<HTMLDivElement | null>(null);
  void tick().then(() => box?.focus({ preventScroll: true }));

  function key(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onclose();
      return;
    }
    if (e.key === "Tab" && box) {
      const els = [...box.querySelectorAll<HTMLElement>("button")];
      if (els.length === 0) return;
      e.preventDefault();
      const i = els.indexOf(document.activeElement as HTMLElement);
      els[(i + (e.shiftKey ? els.length - 1 : 1) + els.length) % els.length]!.focus();
    }
  }
</script>

{#snippet team(t: MatchTeamView, i: number)}
  {@const marks = partyOf(t.players)}
  <section class="mteam" aria-label={teamLabel(i)}>
    <div class="mhead">
      <span></span>
      <b style:color={teamColor(i)}>{teamLabel(i)}</b>
      <span class="hl">Rank</span>
      <span use:tip={"Kills"}>K</span>
      <span use:tip={"Deaths"}>D</span>
      <span use:tip={"Assists"}>A</span>
    </div>
    {#each t.players as p, j (p.puuid)}
      {@const m = marks[j]!}
      {@const isOwner = p.isFocus && !p.isSelf}
      {@const nowToo = !isOwner && !p.isSelf && inLive.has(p.puuid)}
      <div class={["mrow", j % 2 === 0 && "alt", isOwner && "owner", p.isSelf && "mine"]}>
        <div class="party-gutter">
          {#each m.through as th, k (k)}<span class="party-pass" aria-hidden="true" style:--party={th.color} style:--lane={th.lane}></span>{/each}
          {#if m.party}<span
              class="party-link"
              class:to-top={m.party.top}
              class:to-bottom={m.party.bottom}
              style:--party={m.party.color}
              style:--lane={m.party.lane}
              use:tip={m.party.tip}
            ></span>{/if}
        </div>
        <div class="identity">
          <div class="pslot" class:owned={isOwner} use:tip={isOwner ? "The profile you opened" : ""}>
            <div class="portrait" class:party={!!m.party} class:owner-box={isOwner && !m.party} style:--party={m.party?.color}>
              {#if p.agentId}<img {@attach retryImg} src={assetUrl("agent", p.agentId)} alt="" />{/if}
            </div>
            {#if isOwner}<span class="brk tl"></span><span class="brk tr"></span><span class="brk bl"></span><span class="brk br"></span>{/if}
          </div>
          <div class="names">
            <div class={["name-line", isOwner && "owner-name", nowToo && "now-name"]} use:tip={nowToo ? "Also in your current match" : ""}>
              <PlayerName name={p.name} size="board" />
              {#if p.isSelf}<span class="you">You</span>{/if}
            </div>
            <div class="subline" data-ellipsis>{agentName($meta, p.agentId) ?? "—"}</div>
          </div>
        </div>
        <div class="rank">
          {#if isRankedTier(p.tier)}
            <img {@attach retryImg} src={assetUrl("tier", p.tier)} alt="" />
            <b style:color={tierColor(p.tier)} data-ellipsis>{tierName(p.tier, $meta)}</b>
          {:else}
            <span class="none">—</span>
          {/if}
        </div>
        <div class="metric">{num(p.kills)}</div>
        <div class="metric">{num(p.deaths)}</div>
        <div class="metric">{num(p.assists)}</div>
      </div>
    {/each}
  </section>
{/snippet}

<div class="mini-overlay">
  <button type="button" class="backdrop" tabindex="-1" aria-label="Close match" onclick={onclose}></button>
  <div bind:this={box} class="mini" role="dialog" aria-modal="true" aria-label="Match" aria-busy={view === null} tabindex="-1" onkeydown={key}>
    <div class="mtop">
      <div class="map">
        {#if view?.mapId}<img {@attach retryImg} src={assetUrl("mapList", view.mapId)} alt="" />{/if}
        <b>{#if !view || map === undefined}<Skel w={70} h={16} />{:else}{map ?? "—"}{/if}</b>
      </div>
      <div class="score">
        {#if view}
          {#if result}<span class="word" style:color={RES_COLOR[result]}>{RESULT_WORD_BIG[result]}</span>{/if}
          {#if us && them && us.roundsWon !== null && them.roundsWon !== null}
            <span class="big">{us.roundsWon}<span class="colon">:</span>{them.roundsWon}</span>
          {/if}
          {#if when}<span class="when">{when}</span>{/if}
        {:else}
          <Skel w={150} h={22} block />
        {/if}
      </div>
      <button type="button" class="close" aria-label="Close" use:tip={"Close"} onclick={onclose}>
        <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M2 2l8 8M10 2l-8 8" /></svg>
      </button>
    </div>
    {#if view}
      {#each teams as t, i (`${i}:${t.teamId}`)}{@render team(t, i)}{/each}
    {:else}
      {#each [0, 1] as i (i)}
        <section class="mteam" aria-hidden="true">
          <div class="mhead"><span></span><Skel w={90} h={12} /></div>
          {#each [0, 1, 2, 3, 4] as j (j)}
            <div class={["mrow", j % 2 === 0 && "alt"]}>
              <span></span>
              <div class="identity"><Skel w={34} h={34} r={6} block /><Skel w={100} h={13} block /></div>
              <div class="rank"><Skel w={90} h={13} block /></div>
              {#each [0, 1, 2] as k (k)}<div class="metric"><Skel w={18} h={14} /></div>{/each}
            </div>
          {/each}
        </section>
      {/each}
    {/if}
  </div>
</div>

<style>
  .mini-overlay {
    position: fixed;
    inset: 0;
    z-index: 30;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .backdrop {
    position: absolute;
    inset: 0;
    border: 0;
    padding: 0;
    background: rgba(0, 0, 0, 0.6);
    cursor: default;
  }

  .mini {
    --mini-columns: 16px minmax(0, 1fr) 150px 40px 40px 40px;
    position: relative;
    width: 580px;
    max-width: calc(100% - 24px);
    max-height: calc(100% - 24px);
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    border: 1px solid var(--line-control);
    border-radius: 10px;
    background: var(--bg, #0c0b0c);
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.6);
  }

  .mini:focus {
    outline: none;
  }

  .mtop {
    height: 48px;
    flex: none;
    display: flex;
    align-items: center;
    gap: 14px;
    min-width: 0;
  }

  .map {
    position: relative;
    width: 128px;
    height: 46px;
    flex: none;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: 8px;
    display: flex;
    align-items: center;
    padding: 10px;
    background: var(--skel);
  }

  .map img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0.55;
  }

  .map b {
    position: relative;
    font: 700 19px/1 var(--font);
    color: var(--text);
    text-shadow: 0 2px 8px #000;
    white-space: nowrap;
  }

  .score {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 12px;
  }

  .word {
    font: 700 13px/1 var(--font-mono);
    letter-spacing: 0.12em;
  }

  .big {
    font: 700 24px/1 var(--font);
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }

  .colon {
    margin-inline: 4px;
    color: var(--text-muted);
  }

  .when {
    margin-left: auto;
    font: 500 12px/1 var(--font);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .close {
    width: 28px;
    height: 28px;
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
    border: 1px solid var(--line-control);
    border-radius: 6px;
    background: var(--card-head);
    color: var(--text-soft);
    cursor: pointer;
  }

  .close:hover {
    background: var(--button-hover);
  }

  .close svg {
    width: 11px;
    height: 11px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
  }

  .mteam {
    flex: none;
    min-width: 0;
    overflow: hidden;
    border-radius: 6px;
    background: var(--card);
  }

  .mhead {
    height: 26px;
    display: grid;
    grid-template-columns: var(--mini-columns);
    column-gap: 8px;
    align-items: center;
    padding-right: 10px;
    background: #090809;
    border-bottom: 1px solid var(--line);
    font: 600 12px/18px var(--font);
    color: var(--text-muted);
    text-align: center;
  }

  .mhead > b {
    text-align: left;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mhead .hl {
    text-align: left;
    padding-left: 34px;
  }

  .mrow {
    display: grid;
    grid-template-columns: var(--mini-columns);
    column-gap: 8px;
    align-items: center;
    height: 50px;
    padding-right: 10px;
    position: relative;
    border-bottom: 1px solid #1b191a;
    background: #101010;
    min-width: 0;
  }

  .mrow:last-child {
    border-bottom: none;
  }

  .mrow.alt {
    background: var(--row-alternate);
  }

  /* The profile's owner (R227, user 2026-12-21): a lighter row, the name and the portrait box in the owner colour,
     and corner brackets around the box. A party frame keeps its party colour; the brackets still mark the owner. */
  .mini {
    --owner: #b79cff;
    --now: #ffb36b;
  }

  .mrow.owner {
    background: var(--row-hover);
  }

  .pslot {
    position: relative;
    flex: none;
    padding: 3px;
    margin: -3px;
  }

  .portrait.owner-box {
    border: 2px solid var(--owner);
  }

  .brk {
    position: absolute;
    width: 7px;
    height: 7px;
    border: 0 solid var(--owner);
    pointer-events: none;
  }

  .brk.tl { left: -2px; top: -2px; border-left-width: 2px; border-top-width: 2px; border-top-left-radius: 3px; }
  .brk.tr { right: -2px; top: -2px; border-right-width: 2px; border-top-width: 2px; border-top-right-radius: 3px; }
  .brk.bl { left: -2px; bottom: -2px; border-left-width: 2px; border-bottom-width: 2px; border-bottom-left-radius: 3px; }
  .brk.br { right: -2px; bottom: -2px; border-right-width: 2px; border-bottom-width: 2px; border-bottom-right-radius: 3px; }

  .owner-name :global(.n),
  .owner-name :global(.t),
  .owner-name :global(.eye) {
    color: var(--owner);
  }

  /* A player who is also in the user's current live match: the name in its own colour (tooltip says why). */
  .now-name :global(.n),
  .now-name :global(.eye) {
    color: var(--now);
  }

  .mrow.mine:before {
    content: "";
    position: absolute;
    inset: 0 auto 0 0;
    width: 3px;
    background: var(--text-soft);
  }

  /* The user's own row: Live's own-row look (R222). */
  .mrow.mine {
    background: var(--accent-faint);
  }

  .mrow.mine:before {
    background: var(--accent);
  }

  .identity {
    display: flex;
    gap: 8px;
    align-items: center;
    min-width: 0;
  }

  .portrait {
    width: 34px;
    height: 34px;
    flex: none;
    overflow: hidden;
    border: 1px solid var(--line-media);
    border-radius: 6px;
    background: var(--skel);
  }

  .portrait.party {
    border: 2px solid var(--party);
  }

  .portrait img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  .names {
    min-width: 0;
    flex: 1;
  }

  .name-line {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .you {
    flex: none;
    color: var(--accent-text);
    font: 600 12px/1 var(--font);
  }

  .subline {
    margin-top: 2px;
    font: 500 12px/16px var(--font);
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .rank {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .rank img {
    width: 28px;
    height: 28px;
    flex: none;
    object-fit: contain;
  }

  .rank b {
    font: 600 13px/16px var(--font);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  .rank .none {
    color: var(--text-muted);
    padding-left: 34px;
  }

  .metric {
    text-align: center;
    font: 600 17px/22px var(--font);
    color: var(--text);
    font-variant-numeric: tabular-nums;
    border-left: 1px solid var(--line);
  }

  /* Live's party marks (CompactPlayerRow, R208/R209/R218). */
  .party-gutter {
    height: 100%;
    position: relative;
  }

  .party-link {
    position: absolute;
    left: calc(8px - var(--lane, 0) * 5px);
    top: 50%;
    bottom: 50%;
    width: calc(100% + 8px - 8px + var(--lane, 0) * 5px);
    border: 0;
    border-left: 2px solid var(--party);
  }

  .party-pass {
    position: absolute;
    left: calc(8px - var(--lane, 0) * 5px);
    top: 0;
    bottom: 0;
    width: 0;
    border: 0;
    border-left: 2px solid var(--party);
    pointer-events: none;
  }

  .party-link.to-top {
    top: 0;
  }

  .party-link.to-bottom {
    bottom: 0;
  }

  .party-link.to-bottom:not(.to-top) {
    border-top: 2px solid var(--party);
    border-top-left-radius: 8px;
  }

  .party-link.to-top:not(.to-bottom) {
    border-bottom: 2px solid var(--party);
    border-bottom-left-radius: 8px;
  }

  .party-link.to-top.to-bottom:after {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    top: 50%;
    border: 0;
    border-top: 2px solid var(--party);
    transform: translateY(-50%);
  }

  .party-link:before {
    content: "";
    position: absolute;
    right: 1px;
    top: -1px;
    width: 6px;
    height: 6px;
    border: 0;
    border-top: 2px solid var(--party);
    border-right: 2px solid var(--party);
    transform: translateY(-50%) rotate(45deg);
  }

  .party-link.to-top:not(.to-bottom):before {
    top: auto;
    bottom: -1px;
    transform: translateY(50%) rotate(45deg);
  }

  .party-link.to-top.to-bottom:before {
    top: 50%;
  }
</style>
