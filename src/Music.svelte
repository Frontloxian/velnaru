<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  type Track = { path: string; title: string; artist: string | null; album: string | null; track_number: number | null; duration_ms: number | null };
  type Folder = { id: string; path: string; tracks: Track[]; skipped: number };
  type Library = { folders: Folder[] };
  const pageSize = 100;
  const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
  let library = $state<Library | null>(null);
  let busy = $state("");
  let error = $state("");
  let notice = $state("");
  let removing = $state<string | null>(null);
  let query = $state("");
  let artist = $state<string | null>(null);
  let album = $state<string | null>(null);
  let page = $state(0);
  let tracks = $derived((library?.folders.flatMap((folder) => folder.tracks) ?? []).sort(compareTracks));
  let artists = $derived(values(tracks.map((track) => track.artist)));
  let artistTracks = $derived(artist === null ? tracks : tracks.filter((track) => (track.artist ?? "") === artist));
  let albums = $derived(values(artistTracks.map((track) => track.album)));
  let filtered = $derived(artistTracks.filter((track) => {
    if (album !== null && (track.album ?? "") !== album) return false;
    const q = query.trim().toLowerCase();
    return !q || [track.title, track.artist ?? "", track.album ?? "", track.path.split(/[\\/]/).at(-1) ?? ""]
      .some((field) => field.toLowerCase().includes(q));
  }));
  let pages = $derived(Math.max(1, Math.ceil(filtered.length / pageSize)));

  function compareTracks(a: Track, b: Track) {
    return collator.compare(a.artist ?? "", b.artist ?? "") || collator.compare(a.album ?? "", b.album ?? "")
      || (a.track_number ?? Infinity) - (b.track_number ?? Infinity) || collator.compare(a.title, b.title);
  }
  function values(fields: (string | null)[]) {
    return Array.from(new Set(fields.map((field) => field ?? ""))).sort(collator.compare);
  }
  function pathLabel(path: string) { return path.replace(/^\\\\\?\\/, ""); }
  function time(ms: number | null) {
    if (ms === null) return "—";
    const seconds = Math.floor(ms / 1000);
    return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  }
  async function run(label: string, operation: () => Promise<Library | null>, success = "") {
    if (busy) return;
    busy = label;
    error = "";
    notice = "";
    try {
      const updated = await operation();
      if (updated) {
        library = updated;
        notice = success;
        artist = null;
        album = null;
        page = 0;
        removing = null;
      }
    } catch (e) { error = typeof e === "string" ? e : "Could not access the music library."; }
    finally { busy = ""; }
  }
  const load = () => run("Opening library…", () => invoke<Library>("music_library"));
  onMount(() => { void load(); });
  const importFolder = () => run("Choosing or scanning a folder…", () => invoke<Library | null>("import_music_folder"), "Music folder indexed.");
  const update = (id: string, rescan: boolean) => run(rescan ? "Scanning folder…" : "Removing from index…", () => invoke<Library>("update_music_folder", { id, rescan }), rescan ? "Music index refreshed." : "Folder removed from the index. Audio files were left untouched.");
</script>

<section class="panel" aria-label="Music folders">
  <div class="controls">
    <h2>Music folders</h2>
    <button type="button" onclick={importFolder} disabled={!!busy || library === null}>Import folder…</button>
    {#if !library && error}<button type="button" onclick={load} disabled={!!busy}>Retry</button>{/if}
  </div>
  <p>Import music you already own. Velnaru reads tags, but doesn't move, edit, or delete your audio files.</p>
  {#if busy}<p role="status">{busy}</p>{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if notice}<p role="status">{notice}</p>{/if}
  {#if library?.folders.length}
    <ul class="folders">
      {#each library.folders as folder (folder.id)}
        <li>
          <strong class="path">{pathLabel(folder.path)}</strong>
          <p>{folder.tracks.length} {folder.tracks.length === 1 ? "track" : "tracks"}{folder.skipped ? ` · ${folder.skipped} unreadable or skipped entries` : ""}</p>
          <div class="controls">
            <button type="button" onclick={() => update(folder.id, true)} disabled={!!busy}>Rescan</button>
            {#if removing === folder.id}
              <button type="button" onclick={() => update(folder.id, false)} disabled={!!busy}>Confirm removal from index</button>
              <button type="button" onclick={() => { removing = null; }} disabled={!!busy}>Cancel</button>
            {:else}
              <button type="button" onclick={() => { removing = folder.id; }} disabled={!!busy}>Remove folder…</button>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {:else if library}
    <p>No music folders yet.</p>
  {/if}
</section>

{#if library?.folders.length}
  <section class="panel" aria-label="Browse music">
    <h2>Tracks</h2>
    <div class="controls filters">
      <label>Search tracks<input type="search" placeholder="Title, artist, album, or filename" bind:value={query} oninput={() => { page = 0; }} /></label>
      <label>Artist
        <select bind:value={artist} onchange={() => { album = null; page = 0; }}>
          <option value={null}>All artists</option>
          {#each artists as item (item)}<option value={item}>{item || "Unknown artist"}</option>{/each}
        </select>
      </label>
      <label>Album
        <select bind:value={album} onchange={() => { page = 0; }}>
          <option value={null}>All albums</option>
          {#each albums as item (item)}<option value={item}>{item || "Unknown album"}</option>{/each}
        </select>
      </label>
    </div>
    <p>{filtered.length} of {tracks.length} tracks</p>
    {#if filtered.length}
      <div class="table-wrap">
        <table>
          <thead><tr><th scope="col">Title</th><th scope="col">Artist</th><th scope="col">Album</th><th scope="col">Length</th></tr></thead>
          <tbody>
            {#each filtered.slice(page * pageSize, (page + 1) * pageSize) as track (track.path)}
              <tr><td title={pathLabel(track.path)}>{track.title}</td><td>{track.artist ?? "—"}</td><td>{track.album ?? "—"}</td><td>{time(track.duration_ms)}</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
      {#if pages > 1}
        <div class="controls" aria-label="Track pages">
          <button type="button" disabled={page === 0} onclick={() => { page--; }}>Previous</button>
          <span>Page {page + 1} of {pages}</span>
          <button type="button" disabled={page + 1 >= pages} onclick={() => { page++; }}>Next</button>
        </div>
      {/if}
    {:else}
      <p>{tracks.length ? "No tracks match those filters." : "No supported tracks found. Add music and rescan the folder."}</p>
    {/if}
  </section>
{/if}

<style>
  .panel { border: 1px solid var(--border); border-radius: 12px; padding: 14px; margin: 16px 0; background: var(--card); }
  .controls { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; margin: 8px 0; }
  .controls h2 { margin: 0 auto 0 0; }
  button { border: 1px solid var(--border); }
  button:disabled { opacity: .6; cursor: default; }
  .folders { padding: 0; list-style: none; }
  .folders li { border-top: 1px solid var(--border); padding: 8px 0; }
  .path, td { overflow-wrap: anywhere; }
  .filters label { display: grid; gap: 4px; flex: 1 0 145px; min-width: 0; }
  input, select { min-width: 0; max-width: 100%; color: var(--text); background: var(--background); border: 1px solid var(--border); border-radius: 6px; font: inherit; padding: 8px; }
  .table-wrap { overflow-x: auto; }
  table { border-collapse: collapse; width: 100%; table-layout: fixed; }
  th, td { text-align: left; padding: 8px; border-bottom: 1px solid var(--border); }
  th:last-child { width: 70px; }
  .error { color: var(--error); }
</style>
