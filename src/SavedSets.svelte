<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import SourcePicker from "./SourcePicker.svelte";
  import Torrents from "./Torrents.svelte";

  type Entry = { id: string } & (
    { kind: "archive" | "torrent_link"; url: string } | { kind: "torrent_file"; name: string });
  type SavedSet = { id: string; name: string; entries: Entry[] };
  type Edit = { action: "create"; name: string } | { action: "rename"; set: string; name: string }
    | { action: "delete"; set: string } | { action: "add_link"; set: string; link: string }
    | { action: "remove"; set: string; entry: string };

  let sets = $state<SavedSet[]>([]);
  let activeId = $state("");
  let active = $derived(sets.find((set) => set.id === activeId));
  let name = $state("");
  let link = $state("");
  let rename = $state("");
  let confirmingDelete = $state(false);
  let busy = $state(false);
  let error = $state("");
  let review = $state<Entry[]>([]);
  let index = $state(0);
  let queued = $state(0);
  let reviewBusy = $state(false);
  let current = $derived(review[index]);
  let result = $state("");

  onMount(() => { void work(async () => { sets = await invoke<SavedSet[]>("saved_sets"); }); });
  async function work(action: () => Promise<void>) {
    if (busy || current) return;
    busy = true;
    error = "";
    try { await action(); }
    catch (e) { error = typeof e === "string" ? e : "Could not open or change the saved sets."; }
    finally { busy = false; }
  }
  function choose(set?: SavedSet) {
    activeId = set?.id ?? "";
    link = "";
    rename = set?.name ?? "";
    confirmingDelete = false;
    result = "";
  }
  async function edit(change: Edit) {
    await work(async () => {
      sets = await invoke<SavedSet[]>("edit_saved_set", { edit: change });
      if (change.action === "create") { choose(sets.at(-1)); name = ""; }
      if (change.action === "delete") choose();
      if (change.action === "add_link") link = "";
      if (change.action === "rename") rename = active?.name ?? "";
    });
  }
  function importFile(set: string) {
    return work(async () => {
      const answer = await invoke<SavedSet[] | null>("import_saved_torrent", { set });
      if (answer) sets = answer;
    });
  }
  function startReview(entries: Entry[]) {
    if (!entries.length) return;
    error = "";
    result = "";
    review = [...entries];
    index = 0;
    queued = 0;
  }
  function stopReview() {
    result = `${queued} ${queued === 1 ? "source" : "sources"} queued. The saved set hasn't changed.`;
    review = [];
  }
  function advance(added: boolean) {
    if (added) queued++;
    index++;
    if (index >= review.length) stopReview();
  }
  function label(entry: Entry) { return entry.kind === "torrent_file" ? entry.name : entry.url; }
  function setReviewBusy(value: boolean) { reviewBusy = value; }
</script>

{#if current}
  <section class="panel" aria-label="Review saved sources">
    <h2>Review {index + 1} of {review.length} · {active?.name}</h2>
    <p class="source">{label(current)}</p>
    <p>Choose files and a destination for this source, or skip it. No other entry starts automatically.</p>
    <div class="controls">
      <button type="button" disabled={reviewBusy} onclick={() => advance(false)}>Skip source</button>
      <button type="button" disabled={reviewBusy} onclick={stopReview}>End review</button>
    </div>
  </section>
  {#key current.id}
    {#if current.kind === "archive"}
      <SourcePicker ready={true} savedLink={current.url} refresh={async () => {}} onQueued={() => advance(true)} onBusy={setReviewBusy} />
    {:else if current.kind === "torrent_file"}
      <Torrents reviewing savedFile={current.id} onQueued={() => advance(true)} onBusy={setReviewBusy} />
    {:else}
      <Torrents reviewing initialLink={current.url} onQueued={() => advance(true)} onBusy={setReviewBusy} />
    {/if}
  {/key}
{:else}
  <section class="panel" aria-label="Manage download sets">
    <form onsubmit={(event) => { event.preventDefault(); void edit({ action: "create", name }); }}>
      <label for="new-set">New set name</label>
      <div class="controls"><input id="new-set" maxlength="80" bind:value={name} disabled={busy} /><button type="submit" disabled={busy || !name.trim()}>Create set</button></div>
    </form>
    {#if sets.length}
      <label for="choose-set">Open saved set</label>
      <div class="controls">
        <select id="choose-set" value={activeId} disabled={busy} onchange={(event) => choose(sets.find((set) => set.id === event.currentTarget.value))}>
          <option value="">Choose a set…</option>
          {#each sets as set (set.id)}<option value={set.id}>{set.name} ({set.entries.length})</option>{/each}
        </select>
      </div>
    {:else}<p>No saved sets yet.</p>{/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    {#if result}<p role="status">{result}</p>{/if}
  </section>

  {#if active}
    {@const set = active}
    <section class="panel" aria-label="Saved set entries">
      <h2>{set.name}</h2>
      <p>Saved sources stay here independently of your download queues.</p>
      <form onsubmit={(event) => { event.preventDefault(); void edit({ action: "add_link", set: set.id, link }); }}>
        <label for="set-link">Magnet, .torrent URL, or Internet Archive item link</label>
        <div class="controls"><input id="set-link" maxlength="8192" bind:value={link} disabled={busy} /><button type="submit" disabled={busy || !link.trim()}>Save link</button><button type="button" disabled={busy} onclick={() => importFile(set.id)}>Import .torrent…</button></div>
      </form>
      {#if set.entries.length}
        <button type="button" disabled={busy} onclick={() => startReview(set.entries)}>Review all to download…</button>
        <ul>
          {#each set.entries as entry (entry.id)}
            <li>
              <small>{entry.kind === "archive" ? "Internet Archive" : entry.kind === "torrent_file" ? "Imported torrent" : "Torrent link"}</small>
              <div class="source">{label(entry)}</div>
              <div class="controls">
                <button type="button" disabled={busy} onclick={() => startReview([entry])}>Review to download…</button>
                <button type="button" disabled={busy} onclick={() => edit({ action: "remove", set: set.id, entry: entry.id })}>Remove entry</button>
              </div>
            </li>
          {/each}
        </ul>
      {:else}<p>This set is empty.</p>{/if}
      <form onsubmit={(event) => { event.preventDefault(); void edit({ action: "rename", set: set.id, name: rename }); }}>
        <label for="rename-set">Rename set</label>
        <div class="controls"><input id="rename-set" maxlength="80" bind:value={rename} disabled={busy} /><button type="submit" disabled={busy || !rename.trim() || rename.trim() === set.name}>Save name</button></div>
      </form>
      {#if confirmingDelete}
        <p>Delete this set and its saved entries? Queued downloads and downloaded files are not affected.</p>
        <div class="controls"><button type="button" disabled={busy} onclick={() => edit({ action: "delete", set: set.id })}>Delete permanently</button><button type="button" onclick={() => { confirmingDelete = false; }}>Cancel</button></div>
      {:else}
        <button type="button" disabled={busy} onclick={() => { confirmingDelete = true; }}>Delete set…</button>
      {/if}
    </section>
  {/if}
{/if}

<style>
  .panel { border: 1px solid var(--border); border-radius: 12px; padding: 14px; margin: 16px 0; background: var(--card); }
  .controls { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 8px 0; }
  label { display: block; font-weight: 600; margin-top: 12px; }
  input, select { flex: 1 1 200px; min-width: 0; color: var(--text); background: var(--background); border: 1px solid var(--border); border-radius: 6px; font: inherit; padding: 8px; }
  button { border: 1px solid var(--border); }
  button:disabled { opacity: .6; cursor: default; }
  ul { list-style: none; padding: 0; }
  li { border-top: 1px solid var(--border); padding: 8px 0; }
  .source { overflow-wrap: anywhere; }
  .error { color: var(--error); }
</style>
