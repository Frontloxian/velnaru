<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import SourcePicker from "./SourcePicker.svelte";
  import { formatSize as size } from "./formatSize";

  let { openTorrent }: { openTorrent: (link: string) => void } = $props();

  type Status = "queued" | "downloading" | "pausing" | "paused" | "failed" | "complete";
  type Job = {
    id: string; name: string; destination: string; status: Status;
    bytes: number; total: number | null; speed: number; message: string | null;
  };
  type Preferences = { parallel: boolean; limit_kib: number; notifications: boolean };
  type Snapshot = { jobs: Job[]; storage_error: string | null; preferences: Preferences };
  const labels: Record<Status, string> = {
    queued: "Queued", downloading: "Downloading", pausing: "Pausing…",
    paused: "Paused", failed: "Failed", complete: "Complete",
  };
  let busy = $state<string | null>(null);
  let error = $state("");
  let connectionError = $state("");
  let snapshot = $state<Snapshot | null>(null);
  let started = 0;
  let preferences = $state<Preferences | null>(null);
  let saved = $state("");
  let saving = $state(false);

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (saving || !preferences) return;
    saving = true;
    error = "";
    saved = "";
    try {
      await invoke("save_download_preferences", { preferences });
      saved = "Download settings saved.";
      await refresh();
    } catch (e) { error = message(e); }
    finally { saving = false; }
  }

  function message(e: unknown) {
    return typeof e === "string" ? e : "Could not connect to Velnaru’s download service.";
  }

  async function refresh() {
    const request = ++started;
    try {
      const next = await invoke<Snapshot>("download_snapshot");
      if (request !== started) return;
      snapshot = next;
      preferences ??= { ...next.preferences };
      connectionError = "";
    } catch (e) {
      if (request === started) connectionError = message(e);
    }
  }

  onMount(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      await refresh();
      if (!stopped) timer = setTimeout(poll, 500);
    }
    void poll();
    return () => { stopped = true; clearTimeout(timer); };
  });

  async function change(job: Job, action: "pause" | "resume") {
    if (busy) return;
    busy = job.id;
    error = "";
    try {
      await invoke("change_download", { id: job.id, action });
      await refresh();
    } catch (e) {
      error = message(e);
    } finally {
      busy = null;
    }
  }

  function eta(job: Job) {
    if (job.total === null || !job.speed || job.bytes >= job.total) return "";
    const seconds = Math.ceil((job.total - job.bytes) / job.speed);
    if (seconds < 60) return `${seconds}s left`;
    if (seconds < 3600) return `${Math.ceil(seconds / 60)} min left`;
    return `${(seconds / 3600).toFixed(1)} hr left`;
  }
</script>

<SourcePicker ready={snapshot !== null} {refresh} {openTorrent} />

{#if error || connectionError || snapshot?.storage_error}
  <p class="error" role="alert">{error || connectionError || snapshot?.storage_error}</p>
{/if}

<details class="preferences">
  <summary>Download settings</summary>
  {#if preferences}
    <form onsubmit={save}>
      <label><input type="checkbox" bind:checked={preferences.parallel} /> Use parallel transfers for supported large files</label>
      <label for="speed-limit">Speed cap (KiB/s; 0 means unlimited)</label>
      <input id="speed-limit" type="number" min="0" max="1048576" step="1" required bind:value={preferences.limit_kib} />
      <label><input type="checkbox" bind:checked={preferences.notifications} /> Notify when a download finishes</label>
      <p>A speed cap uses one stream. Speed settings apply to the next download or resume.</p>
      <button type="submit" disabled={saving}>Save download settings</button>
      {#if saved}<p role="status">{saved}</p>{/if}
    </form>
  {/if}
</details>

<section aria-labelledby="queue-title">
  <h2 id="queue-title">Transfer queue</h2>
  {#if !snapshot}
    <p>{connectionError ? "Queue unavailable" : "Loading queue…"}</p>
  {:else if snapshot.jobs.length === 0}
    <div class="empty"><img src="/velnaru.svg" width="64" height="64" alt="" /><h2>No downloads yet</h2><p>Save a direct link to start your first transfer.</p></div>
  {:else}
    <ul>
      {#each snapshot.jobs as job (job.id)}
        <li>
          <div class="details">
            <div class="row-title"><strong>{job.name}</strong><span class="status">{labels[job.status]}</span></div>
            <p class="destination" title={job.destination}>{job.destination}</p>
            {#if job.total !== null && job.total > 0}
              <progress aria-label={'Progress for ' + job.name} max={job.total} value={Math.min(job.bytes, job.total)}></progress>
            {:else if job.status === "downloading"}
              <progress aria-label={'Progress for ' + job.name}></progress>
            {/if}
            <p class="metrics">{size(job.bytes)}{job.total !== null ? ` / ${size(job.total)}` : ""}{job.speed ? ` · ${size(job.speed)}/s` : ""}{eta(job) ? ` · ${eta(job)}` : ""}</p>
            {#if job.message}<p class="detail-message" class:error={job.status === "failed"}>{job.message}</p>{/if}
          </div>
          {#if job.status === "queued" || job.status === "downloading"}
            <button type="button" aria-label={'Pause ' + job.name} disabled={busy !== null} onclick={() => change(job, "pause")}>Pause</button>
          {:else if job.status === "paused" || job.status === "failed"}
            <button type="button" aria-label={(job.status === "failed" ? 'Retry ' : 'Resume ') + job.name} disabled={busy !== null} onclick={() => change(job, "resume")}>{job.status === "failed" ? "Retry" : "Resume"}</button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .preferences { border: 1px solid var(--border); border-radius: 12px; margin: 0 0 24px; padding: 12px; background: var(--card); }
  summary { cursor: pointer; font-weight: 600; }
  form { display: grid; justify-items: start; gap: 8px; margin-top: 10px; }
  form p { margin: 0; }
  input { accent-color: var(--accent); }
  input[type="number"] { background: var(--background); color: var(--text); border: 1px solid var(--border); border-radius: 6px; font: inherit; padding: 6px; }

  button { flex-shrink: 0; border-color: var(--border); background: var(--selected); }
  button:disabled { opacity: .58; cursor: default; }
  .destination, .metrics, .detail-message { font-size: .86rem; }
  ul { margin: 12px 0 0; padding: 0; list-style: none; display: grid; gap: 8px; }
  li { display: flex; align-items: center; gap: 12px; padding: 12px; background: var(--card); border: 1px solid var(--border); border-radius: 12px; }
  .details { flex: 1; min-width: 0; }
  .row-title { display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px 10px; }
  strong { overflow-wrap: anywhere; }
  .status { color: var(--accent); font-size: .82rem; }
  .destination { margin-top: 4px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  progress { width: 100%; height: .65rem; margin-top: 8px; accent-color: var(--accent); }
  .error { color: var(--error); }
  .empty { margin-top: 12px; min-height: 185px; }
</style>
