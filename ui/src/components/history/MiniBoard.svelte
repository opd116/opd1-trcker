<!--
  R227 (user, 2026-12-21): the scoreboard of a match opened from ANOTHER player's Recent matches in the profile drawer,
  laid out like the Live match so it reads calmly: a Live-style header (the map box, the result and the score), then
  one compact panel per team with the Live team strip (team name, then the column headings) and 5 short rows. Each
  row: agent portrait, name (hidden-name rules through `PlayerName`), agent + MVP badge under it, rank, then the
  player's Kills, Deaths and Assists in their own columns, K/D and ACS. Both teams fit the 700×860 window without
  scrolling. The data is the same `match_details` view as the full scoreboard (a DB read; nothing new is asked of
  Riot). The profiled player's row carries the accent edge; the user's own row (when they played) Live's light own-row tint and `YOU`.
-->
<script lang="ts">
  import { assetUrl } from "../../lib/assets";
  import { byAcs, halvesLine, heroMeta, kdOf, RESULT_WORD_BIG } from "../../lib/historyv2";
  import { retryImg } from "../../lib/imgRetry";
  import { agentName, isRankedTier, mapName } from "../../lib/meta";
  import { meta } from "../../lib/stores";
  import { tierColor, tierName } from "../../lib/theme";
  import { ACS_TIP } from "../../lib/tips";
  import { tip } from "../../lib/tooltip.svelte";
  import type { MatchDetailsView, MatchTeamView, Result } from "../../lib/types";
  import Skel from "../Skel.svelte";
  import PlayerName from "./PlayerName.svelte";

  let {
    view,
    teamLabel,
    mvp,
  }: {
    /** null while the match loads. */
    view: MatchDetailsView | null;
    teamLabel: (i: number) => string;
    mvp: { match: string | null; team: Set<string> };
  } = $props();

  const teams = $derived(view?.teams ?? []);
  const noTeams = $derived(teams.length < 2);
  const us = $derived(teams[0] ?? null);
  const them = $derived(teams[1] ?? null);
  const result = $derived<Result | null>(noTeams ? null : (us?.result ?? null));
  const map = $derived(view && view.mapId ? mapName($meta, view.mapId) : null);
  const halves = $derived(view ? halvesLine(view) : null);

  const RES_COLOR = { win: "var(--win)", loss: "var(--loss)", draw: "var(--text-dim)" } as const;
  const teamColor = (i: number) => (noTeams ? "var(--accent)" : i === 0 ? "var(--ally)" : "var(--enemy)");
  const num = (n: number | null) => (n === null ? "—" : String(Math.round(n)));
  /** Sentence case like Live's `Your team` / `Enemy team`. */
  const sentence = (s: string) => (s === s.toUpperCase() ? s.charAt(0) + s.slice(1).toLowerCase() : s);
</script>

{#snippet team(t: MatchTeamView, i: number)}
  <section class="mteam" aria-label={sentence(teamLabel(i))}>
    <div class="mhead">
      <div class="tname">
        <b class="tl" style:color={teamColor(i)} data-ellipsis>{sentence(teamLabel(i))}</b>
        {#if !noTeams}<span class="tsc">{t.roundsWon ?? "—"}</span>{/if}
      </div>
      <span class="hl">Rank</span>
      <span use:tip={"Kills"}>K</span>
      <span use:tip={"Deaths"}>D</span>
      <span use:tip={"Assists"}>A</span>
      <span>K/D</span>
      <span use:tip={ACS_TIP}>ACS</span>
    </div>
    {#each byAcs(t.players) as p, j (p.puuid)}
      <div class={["mrow", j % 2 === 0 && "alt", p.isFocus && !p.isSelf && "mark", p.isSelf && "self"]}>
        <div class="who">
          {#if p.agentId}<img {@attach retryImg} class="agent" src={assetUrl("agent", p.agentId)} alt="" />{:else}<div class="agent"></div>{/if}
          <div class="names">
            <PlayerName name={p.name} size="board" />
            <div class="sub">
              <span class="an" data-ellipsis>{agentName($meta, p.agentId) ?? "—"}</span>
              {#if p.isSelf}<span class="you">YOU</span>{/if}
              {#if mvp.match === p.puuid}<span class="mvp">MATCH MVP</span>{:else if mvp.team.has(p.puuid)}<span class="mvp">TEAM MVP</span>{/if}
            </div>
          </div>
        </div>
        <div class="rk">
          {#if isRankedTier(p.tier)}
            <img {@attach retryImg} src={assetUrl("tier", p.tier)} alt="" /><span style:color={tierColor(p.tier)} data-ellipsis>{tierName(p.tier, $meta)}</span>
          {:else}
            <span class="none">—</span>
          {/if}
        </div>
        <span class="n">{num(p.kills)}</span>
        <span class="n">{num(p.deaths)}</span>
        <span class="n">{num(p.assists)}</span>
        <span class="n soft">{kdOf(p.kills, p.deaths)}</span>
        <span class="n acs">{num(p.acs)}</span>
      </div>
    {/each}
  </section>
{/snippet}

{#if view}
  <div class="mtop">
    <div class="mapbox">
      {#if view.mapId}<img {@attach retryImg} src={assetUrl("mapList", view.mapId)} alt="" />{/if}
      <b>{#if map === undefined}<Skel w={80} h={18} />{:else}{map ?? "—"}{/if}</b>
    </div>
    <div class="mres">
      <div class="line1">
        {#if result}<span class="word" style:color={RES_COLOR[result]}>{RESULT_WORD_BIG[result]}</span>{/if}
        {#if !noTeams && us && them && us.roundsWon !== null && them.roundsWon !== null}
          <span class="score">{us.roundsWon}<span class="colon">:</span>{them.roundsWon}</span>
        {/if}
      </div>
      <div class="line2">
        <span class="meta" data-ellipsis>{teams.length === 0 ? "—" : heroMeta(view)}</span>
        {#if halves}<span class="halves">{halves}</span>{/if}
      </div>
    </div>
  </div>
  {#each teams as t, i (`${i}:${t.teamId}`)}{@render team(t, i)}{/each}
{:else}
  <div class="mtop" aria-hidden="true">
    <div class="mapbox"><Skel w={80} h={18} /></div>
    <div class="mres"><Skel w={160} h={18} block /><Skel w={240} h={11} block /></div>
  </div>
  {#each [0, 1] as i (i)}
    <section class="mteam" aria-hidden="true">
      <div class="mhead"><Skel w={90} h={12} /></div>
      {#each [0, 1, 2, 3, 4] as j (j)}
        <div class={["mrow", j % 2 === 0 && "alt"]}>
          <div class="who"><Skel w={34} h={34} r={6} block /><Skel w={110} h={13} block /></div>
          <div class="rk"><Skel w={90} h={13} block /></div>
          {#each [0, 1, 2, 3, 4] as k (k)}<span class="n"><Skel w={20} h={13} /></span>{/each}
        </div>
      {/each}
    </section>
  {/each}
{/if}

<style>
  .mtop {
    height: 58px;
    flex: none;
    display: flex;
    align-items: center;
    gap: 16px;
    min-width: 0;
  }

  .mapbox {
    position: relative;
    width: 150px;
    height: 56px;
    flex: none;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: 8px;
    display: flex;
    align-items: center;
    padding: 12px;
    background: var(--skel);
  }

  .mapbox img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0.55;
  }

  .mapbox b {
    position: relative;
    font: 700 23px/1 var(--font);
    color: var(--text);
    text-shadow: 0 2px 8px #000;
    white-space: nowrap;
  }

  .mres {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .line1,
  .line2 {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
    min-width: 0;
  }

  .word {
    font: 700 13px/1 var(--font-mono);
    letter-spacing: 0.12em;
  }

  .score {
    margin-left: auto;
    font: 700 26px/1 var(--font);
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }

  .colon {
    margin-inline: 5px;
    color: var(--text-muted);
  }

  .meta {
    min-width: 0;
    font: 500 12px/1.2 var(--font);
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .halves {
    flex: none;
    font: 500 12px/1.2 var(--font);
    color: var(--text-2);
    white-space: nowrap;
  }

  .mteam {
    --mini-columns: minmax(0, 1fr) 128px 30px 30px 30px 38px 38px;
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
    padding: 0 12px;
    background: #090809;
    border-bottom: 1px solid var(--line);
    font: 600 12px/18px var(--font);
    color: var(--text-muted);
    text-align: center;
  }

  .tname {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }

  .mhead .tl {
    text-align: left;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mhead .tsc {
    font: 700 14px/18px var(--font);
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }

  .mhead .hl {
    text-align: left;
    padding-left: 30px;
  }

  .mrow {
    display: grid;
    grid-template-columns: var(--mini-columns);
    column-gap: 8px;
    align-items: center;
    height: 50px;
    padding: 0 12px;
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

  /* The user's own row, when they played in it: Live's own-row tint (R222); the edge stays the profiled player's. */
  .mrow.self {
    background: var(--accent-faint);
  }

  .mrow.mark:before {
    content: "";
    position: absolute;
    inset: 0 auto 0 0;
    width: 3px;
    background: var(--accent);
  }

  .who {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .agent {
    width: 34px;
    height: 34px;
    flex: none;
    border: 1px solid var(--line-media);
    border-radius: 6px;
    background: var(--skel);
    object-fit: contain;
    display: block;
  }

  .names {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .sub {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    font: 500 12px/16px var(--font);
    color: var(--text-muted);
  }

  .an {
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .you,
  .mvp {
    flex: none;
    font: 700 9px/1 var(--font-mono);
    padding: 2px 3px;
    border-radius: 3px;
  }

  .you {
    color: var(--on-accent);
    background: var(--accent);
  }

  .mvp {
    color: var(--mvp);
    border: 1px solid rgba(240, 199, 94, 0.45);
  }

  .rk {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font: 600 13px/16px var(--font);
    white-space: nowrap;
  }

  .rk img {
    width: 24px;
    height: 24px;
    flex: none;
    object-fit: contain;
  }

  .rk span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .rk .none {
    color: var(--text-muted);
    padding-left: 30px;
  }

  .n {
    text-align: center;
    font: 600 16px/20px var(--font);
    color: var(--text);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .n.soft {
    font-size: 14px;
    color: var(--text-soft);
  }

  .n.acs {
    font-size: 15px;
    color: var(--text-soft);
  }
</style>
