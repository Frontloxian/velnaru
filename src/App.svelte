<script lang="ts">
  import Downloads from "./Downloads.svelte";
  import Torrents from "./Torrents.svelte";
  type View = "downloads" | "torrents" | "music";
  let torrentLink = $state("");

  function openTorrent(link: string) {
    torrentLink = link;
    view = "torrents";
  }

  type Theme = "dark" | "light";
  const themeKey = "velnaru.theme";
  let view: View = $state("downloads");
  let theme: Theme = $state(localStorage.getItem(themeKey) === "light" ? "light" : "dark");

  function toggleTheme() {
    theme = theme === "dark" ? "light" : "dark";
    localStorage.setItem(themeKey, theme);
  }
</script>

<div class="shell" data-theme={theme}>
  <aside>
    <div class="brand"><img src="/velnaru.svg" width="42" height="42" alt="" />Velnaru</div>
    <nav aria-label="Workspaces">
      <button type="button" aria-pressed={view === "downloads"} onclick={() => (view = "downloads")}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v12m-4-4 4 4 4-4M5 17v3h14v-3" /></svg>
        Downloads
      </button>
      <button type="button" aria-pressed={view === "torrents"} onclick={() => openTorrent("")}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 3v15m-4-4 4 4 4-4m6 7V6m-4 4 4-4 4 4" /></svg>
        Torrents
      </button>
      <button type="button" aria-pressed={view === "music"} onclick={() => (view = "music")}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9 17V6l10-2v11M9 17a2.5 2.5 0 1 1-2.5-2.5H9m10 .5a2.5 2.5 0 1 1-2.5-2.5H19" /></svg>
        Music
      </button>
    </nav>
    <button class="theme" type="button" aria-pressed={theme === "light"} onclick={toggleTheme}>Light theme</button>
  </aside>

  <main>
    <header>
      <p class="eyebrow">M4 · Source preview</p>
      <h1>{view === "downloads" ? "Downloads" : view === "torrents" ? "Torrents" : "Music"}</h1>
      <p>{view === "downloads" ? "Manage your transfers in one place." : view === "torrents" ? "Choose what to download from BitTorrent." : "A home for the music you already own."}</p>
    </header>
    {#if view === "downloads"}
      <Downloads {openTorrent} />
    {:else if view === "torrents"}
      <Torrents initialLink={torrentLink} />
    {:else}
      <section class="empty" aria-labelledby="empty-title">
        <img src="/velnaru.svg" width="72" height="72" alt="" />
        <h2 id="empty-title">Your library starts here</h2>
        <p>Folder import and playback arrive in later milestones.</p>
      </section>
    {/if}
  </main>
</div>
