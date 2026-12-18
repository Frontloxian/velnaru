<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { formatSize } from "./formatSize";

  type File = { id: number; path: string; bytes: number };
  type Preview = { token: string; name: string; files: File[] };
  type Row = {
    id: string; name: string; folder: string; state: string; total: number; bytes: number | null;
    uploaded: number; seeding_enabled: boolean; download_speed: number; upload_speed: number; error: string | null;
  };
  let { initialLink = "", savedFile, reviewing = false, onQueued, onBusy }: {
    initialLink?: string; savedFile?: string; reviewing?: boolean;
    onQueued?: () => void; onBusy?: (busy: boolean) => void;
  } = $props();
  let link = $state("");
  let preview = $state<Preview | null>(null);
  let selected = $state<number[]>([]);
  let seed = $state(false);
  let rows = $state<Row[]>([]);
  let busy = $state("");
  let error = $state("");
  let pollError = $state("");
  let generation = 0;
  const states: Record<string, string> = { live: "Downloading", paused: "Paused", initializing: "Checking files…", seeding: "Seeding", complete: "Complete", error: "Error" };

  function message(e: unknown) { return typeof e === "string" ? e : "Could not connect to the torrent engine."; }
  async function refresh() {
    const id = ++generation;
    try {
      const result = await invoke<Row[]>("torrent_snapshot");
      if (id === generation) { rows = result; pollError = ""; }
    } catch (e) { if (id === generation) pollError = message(e); }
  }
  onMount(() => {
    link = initialLink;
    if (reviewing) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      await refresh();
      if (!stopped) timer = setTimeout(poll, 1000);
    }
    void poll();
    return () => { stopped = true; clearTimeout(timer); };
  });
  async function run(label: string, action: () => Promise<void>) {
    if (busy) return;
    busy = label;
    onBusy?.(true);
    error = "";
    try { await action(); }
    catch (e) { error = message(e); }
    finally { busy = ""; onBusy?.(false); }
  }
  function inspect(input: string | null) {
    return run("Opening torrent…", async () => {
      const result = await invoke<Preview | null>("inspect_torrent", { link: input, savedFile });
      if (result) {
        preview = result;
        selected = result.files.map((f) => f.id);
        seed = false;
      }
    });
  }
  function add() {
    if (!preview) return;
    const token = preview.token;
    return run("Adding torrent…", async () => {
      if (await invoke<boolean>("queue_torrent", { token, selected, seed })) {
        preview = null;
        link = "";
        if (!reviewing) await refresh();
        onQueued?.();
      }
    });
  }
  function control(id: string, action: string) {
    return run(action === "pause" ? "Pausing…" : "Resuming…", async () => {
      await invoke("torrent_control", { id, action });
      await refresh();
    });
  }
</script>

{#if reviewing}
  <section class="panel" aria-label="Open a saved torrent">
    <button type="button" disabled={!!busy} onclick={() => inspect(savedFile ? null : initialLink)}>Show torrent files</button>
    <p>Magnet lookups contact trackers and peers, which can see your IP address.</p>
  </section>
{:else}
<section class="panel" aria-label="Open a torrent">
  <form onsubmit={(event) => { event.preventDefault(); if (link.trim()) void inspect(link.trim()); }}>
    <label for="torrent-link">Magnet or .torrent link</label>
    <div class="buttons">
      <input id="torrent-link" bind:value={link} maxlength="8192" placeholder="Paste a magnet or HTTP(S) .torrent link" spellcheck="false" disabled={!!busy} />
      <button type="submit" disabled={!link.trim() || !!busy}>Show files</button>
      <button type="button" onclick={() => inspect(null)} disabled={!!busy}>Open .torrent file…</button>
    </div>
  </form>
  <p>Magnet lookups contact peers and trackers before files can be selected. Peers can see your IP address. Torrenting can upload pieces while downloading.</p>
</section>
{/if}

{#if busy}<p role="status">{busy}</p>{/if}
{#if error || pollError}<p class="error" role="alert">{error || pollError}</p>{/if}

{#if preview}
  <section class="panel" aria-label="Torrent files">
    <h2>{preview.name}</h2>
    <div class="buttons">
      <button type="button" onclick={() => { selected = preview?.files.map((f) => f.id) ?? []; }} disabled={!!busy}>Select all</button>
      <button type="button" onclick={() => { selected = []; }} disabled={!!busy}>Unselect all</button>
    </div>
    <ul class="files">
      {#each preview.files as file (file.id)}
        <li><label><input type="checkbox" value={file.id} bind:group={selected} disabled={!!busy} /> {file.path} <small>{formatSize(file.bytes)}</small></label></li>
      {/each}
    </ul>
    <label><input type="checkbox" bind:checked={seed} disabled={!!busy} /> Keep seeding after the selected files finish</label>
    <div class="buttons">
      <button type="button" onclick={add} disabled={!!busy || !selected.length}>Choose folder and download…</button>
      <button type="button" onclick={() => { preview = null; }} disabled={!!busy}>Dismiss</button>
      <span>{selected.length} selected</span>
    </div>
  </section>
{/if}

{#if !reviewing}
<section aria-label="Torrent queue">
  <h2>Torrent queue</h2>
  {#if !rows.length}<p>No torrents in the queue.</p>{/if}
  {#each rows as row (row.id)}
    <article class="panel">
      <div class="buttons"><strong>{row.name}</strong><span>{states[row.state] ?? row.state}</span></div>
      <p class="path">{row.folder.replace(/^\\\\\?\\/, "")}</p>
      {#if row.bytes !== null && row.total > 0}
        <progress aria-label="Download progress" max={row.total} value={Math.min(row.bytes, row.total)}></progress>
      {/if}
      <p>{row.bytes === null ? "Not checked this session" : formatSize(row.bytes)} / {formatSize(row.total)} · Uploaded {formatSize(row.uploaded)} this session</p>
      {#if row.download_speed || row.upload_speed}<p>↓ {formatSize(row.download_speed)}/s · ↑ {formatSize(row.upload_speed)}/s</p>{/if}
      {#if row.error}<p class="error">{row.error}</p>{/if}
      <p>{row.seeding_enabled ? "Seeding enabled after completion" : "Stops sharing after completion"}</p>
      {#if ["initializing", "live", "seeding"].includes(row.state)}
        <button type="button" onclick={() => control(row.id, "pause")} disabled={!!busy}>Pause</button>
      {:else if ["paused", "error"].includes(row.state) || (row.state === "complete" && row.seeding_enabled)}
        <button type="button" onclick={() => control(row.id, "resume")} disabled={!!busy}>{row.state === "complete" ? "Resume seeding" : "Resume"}</button>
      {/if}
    </article>
  {/each}
</section>
{/if}

<style>
  .panel { border: 1px solid var(--border); border-radius: 12px; padding: 14px; margin: 16px 0; background: var(--card); }
  .buttons { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 8px 0; }
  input:not([type="checkbox"]) { flex: 1 1 240px; min-width: 0; color: var(--text); background: var(--background); border: 1px solid var(--border); border-radius: 6px; font: inherit; padding: 8px; }
  input, progress { accent-color: var(--accent); }
  progress { width: 100%; }
  button { border: 1px solid var(--border); }
  button:disabled { opacity: .6; cursor: default; }
  .files { list-style: none; padding: 0; max-height: 260px; overflow: auto; }
  .files li { padding: 4px 0; overflow-wrap: anywhere; }
  small, .path { color: var(--muted); overflow-wrap: anywhere; }
  .error { color: var(--error); }
</style>
