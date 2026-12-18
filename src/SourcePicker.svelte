<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { formatSize } from "./formatSize";

  type FileEntry = { name: string; save_as: string; url: string; size: number | null };
  type Version = { label: string; id: number | null; source: FileEntry };
  type Catalog = { type: "direct" }
    | { type: "versions"; versions: Version[]; more: boolean }
    | { type: "files"; files: FileEntry[]; more: boolean; skipped: number };
  type Mode = "releases" | "tags";

  let { ready, refresh, openTorrent, savedLink, onQueued, onBusy }: {
    ready: boolean; refresh: () => Promise<void>; openTorrent?: (link: string) => void;
    savedLink?: string; onQueued?: () => void; onBusy?: (busy: boolean) => void;
  } = $props();
  let input = $state("");
  let source = $state("");
  let busy = $state(false);
  let error = $state("");
  let note = $state("");
  let kind = $state<"github" | "archive" | null>(null);
  let mode = $state<Mode>("releases");
  let versions = $state<Version[]>([]);
  let version = $state<Version | null>(null);
  let versionIndex = $state("");
  let versionPage = $state(1);
  let assetPage = $state(1);
  let moreVersions = $state(false);
  let moreAssets = $state(false);
  let files = $state<FileEntry[]>([]);
  let skipped = $state(0);
  let query = $state("");
  let selected = $state(new Set<string>());
  let visible = $derived(files.filter((file) => file.name.toLowerCase().includes(query.trim().toLowerCase())));
  let chosen = $derived(files.filter((file) => selected.has(file.url)));
  let knownTotal = $derived(chosen.reduce((sum, file) => sum + (file.size ?? 0), 0));
  let unknownCount = $derived(chosen.filter((file) => file.size === null).length);

  function clearFiles() {
    version = null;
    files = [];
    selected = new Set();
    query = "";
    assetPage = 1;
    moreAssets = false;
    skipped = 0;
  }

  async function work(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    onBusy?.(true);
    error = "";
    note = "";
    try { await action(); }
    catch (e) { error = typeof e === "string" ? e : "Could not complete the request. Run Velnaru in the desktop app and try again."; }
    finally { busy = false; onBusy?.(false); }
  }

  function browse(url: string, mode: Mode | "assets", page = 1, release: number | null = null) {
    return invoke<Catalog>("browse_source", { url, mode, page, release });
  }

  function open(event: SubmitEvent) {
    event.preventDefault();
    const link = savedLink ?? input.trim();
    if (!ready || !link) return;
    if (/^magnet:/i.test(link)) { openTorrent?.(link); return; }
    if (URL.canParse(link)) {
      const url = new URL(link);
      if (["http:", "https:"].includes(url.protocol) && /\.torrent$/i.test(url.pathname)) {
        openTorrent?.(link);
        return;
      }
    }
    void work(async () => {
      kind = null;
      versionIndex = "";
      clearFiles();
      const result = await browse(link, "releases");
      if (result.type === "direct") {
        if (await invoke<boolean>("add_download", { url: link })) {
          input = "";
          await refresh();
        }
        return;
      }
      source = link;
      if (result.type === "versions") {
        kind = "github";
        mode = "releases";
        versions = result.versions;
        moreVersions = result.more;
        versionPage = 1;
      } else {
        kind = "archive";
        files = result.files;
        skipped = result.skipped;
      }
    });
  }

  function list(nextMode: Mode, append = false) {
    void work(async () => {
      const page = append ? versionPage + 1 : 1;
      const result = await browse(source, nextMode, page);
      if (result.type !== "versions") return;
      if (!append) {
        versionIndex = "";
        clearFiles();
      }
      mode = nextMode;
      versions = append ? [...versions, ...result.versions] : result.versions;
      moreVersions = result.more;
      versionPage = page;
    });
  }

  function loadVersion(next: Version | null, append = false) {
    void work(async () => {
      if (!next) { clearFiles(); return; }
      const page = append ? assetPage + 1 : 1;
      const result = next.id === null ? null : await browse(source, "assets", page, next.id);
      const rows = result?.type === "files" ? result : null;
      if (!append) clearFiles();
      const old = new Set(files.map((file) => file.url));
      files = [...(append ? files : [next.source]), ...(rows?.files.filter((file) => !old.has(file.url)) ?? [])];
      moreAssets = rows?.more ?? false;
      skipped += rows?.skipped ?? 0;
      assetPage = page;
      version = next;
    });
  }

  function toggle(url: string, checked: boolean) {
    const next = new Set(selected);
    if (checked) next.add(url); else next.delete(url);
    selected = next;
  }

  function queueFiles() {
    void work(async () => {
      const count = await invoke<number>("add_source_files", {
        files: chosen.map((file) => ({ name: file.save_as, url: file.url })),
      });
      if (count) {
        selected = new Set();
        note = `Queued ${count} ${count === 1 ? "file" : "files"}.`;
        await refresh();
        onQueued?.();
      }
    });
  }
</script>

{#if savedLink}
  <form onsubmit={open}>
    <p class="source">{savedLink}</p>
    <button type="submit" disabled={busy || !ready}>Show Archive files</button>
  </form>
{:else}
<form onsubmit={open}>
  <label for="download-link">Download link</label>
  <div class="controls">
    <input id="download-link" bind:value={input} placeholder="Paste a file, GitHub repo, or Archive item link" maxlength="8192" spellcheck="false" autocomplete="off" disabled={busy} />
    <button type="submit" disabled={!input.trim() || busy || !ready}>Continue</button>
  </div>
  <p>Direct files open Save As. GitHub repositories and Internet Archive items open a picker. Magnet and .torrent links go to Torrents.</p>
</form>
{/if}

{#if kind}
  <section class="picker" aria-labelledby="source-title" aria-busy={busy}>
    <h2 id="source-title">{kind === "github" ? "GitHub files" : "Internet Archive files"}</h2>
    <p class="source">{source}</p>
    <fieldset disabled={busy}>
      {#if kind === "github"}
        <div class="controls">
          <button type="button" aria-pressed={mode === "releases"} onclick={() => list("releases")}>Releases</button>
          <button type="button" aria-pressed={mode === "tags"} onclick={() => list("tags")}>Tags (Source ZIP)</button>
        </div>
        <label for="source-version">{mode === "releases" ? "Release" : "Tag"}</label>
        <div class="controls">
          <select id="source-version" value={versionIndex} onchange={(event) => { versionIndex = event.currentTarget.value; clearFiles(); }}>
            <option value="">{versions.length ? "Choose a version…" : "No versions found"}</option>
            {#each versions as item, index}
              <option value={String(index)}>{item.label}</option>
            {/each}
          </select>
          <button type="button" disabled={versionIndex === ""} onclick={() => loadVersion(versions[Number(versionIndex)])}>Show files</button>
          {#if moreVersions}<button type="button" onclick={() => list(mode, true)}>Load more versions</button>{/if}
        </div>
        {#if !versions.length && mode === "releases"}<p>No releases found. Try Tags for source ZIPs.</p>{/if}
      {/if}

      {#if kind === "archive" || version}
        {#if files.length}
          <label for="source-search">Find files</label>
          <input id="source-search" type="search" bind:value={query} placeholder="Filter by filename" />
          <div class="controls">
            <button type="button" onclick={() => selected = new Set(files.map((file) => file.url))}>Select all</button>
            <button type="button" disabled={!chosen.length} onclick={() => selected = new Set()}>Unselect all</button>
          </div>
          <p class="source">Select all includes every loaded file, even if the filter hides it.</p>
          {#if visible.length}
            <ul aria-label="Available files">
              {#each visible as file (file.url)}
                <li><label><input type="checkbox" checked={selected.has(file.url)} onchange={(event) => toggle(file.url, event.currentTarget.checked)} />
                  <span>{file.name}{#if file.name !== file.save_as}<small>Saves as {file.save_as}</small>{/if}</span>
                  <small>{file.size === null ? "Size unknown" : formatSize(file.size)}</small>
                </label></li>
              {/each}
            </ul>
          {:else}<p>No filenames match the filter.</p>{/if}
        {:else}<p>No selectable files were found.</p>{/if}
        {#if moreAssets && version}<button type="button" onclick={() => loadVersion(version, true)}>Load more files</button>{/if}
        {#if skipped}<p>{skipped} entries omitted (unavailable, metadata, duplicate, or unsupported filenames).</p>{/if}
        <div class="controls summary">
          <button type="button" disabled={!chosen.length || !ready} onclick={queueFiles}>Choose folder and queue…</button>
          <span>{chosen.length} selected · {formatSize(knownTotal)} known{unknownCount ? ` · ${unknownCount} unknown size` : ""}</span>
        </div>
      {/if}
    </fieldset>
  </section>
{/if}
{#if busy}<p role="status">Working…</p>{/if}
{#if note}<p role="status">{note}</p>{/if}
{#if error}<p class="error" role="alert">{error}</p>{/if}

<style>
  form, .picker { margin: 24px 0; border: 1px solid var(--border); border-radius: 14px; background: var(--card); padding: 16px; }
  label { display: block; font-weight: 650; margin: 8px 0; }
  .controls { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin: 8px 0; }
  input:not([type="checkbox"]), select { min-width: 0; min-height: 40px; flex: 1; color: var(--text); background: var(--background); border: 1px solid var(--border); border-radius: 8px; padding: 8px 10px; font: inherit; }
  #source-search { width: 100%; }
  input:focus-visible, select:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  input[type="checkbox"] { accent-color: var(--accent); }
  button { border-color: var(--border); }
  button:disabled { opacity: .58; cursor: default; }
  form p, .source, .summary, small { font-size: .86rem; }
  .source { overflow-wrap: anywhere; }
  fieldset { border: 0; min-width: 0; margin: 12px 0 0; padding: 0; }
  ul { padding: 0; list-style: none; max-height: 290px; overflow-y: auto; border: 1px solid var(--border); border-radius: 8px; }
  li + li { border-top: 1px solid var(--border); }
  li label { padding: 8px; margin: 0; display: grid; grid-template-columns: auto 1fr auto; gap: 8px; align-items: start; overflow-wrap: anywhere; cursor: pointer; }
  small { display: block; color: var(--muted); }
  .error { color: var(--error); }
</style>
