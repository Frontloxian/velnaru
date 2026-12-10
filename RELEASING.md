# Publishing a Velnaru Windows preview

Release preview assets are built and published by the **Windows preview** GitHub Actions workflow. A tag push alone does not build or publish anything. The workflow excludes the older `v0.2.0` and source-only `v0.2.1` tags. Use PowerShell with GitHub CLI (`gh auth status`; `gh auth login` if needed). The repository must allow Actions; the publish job requests `contents: write` on its own job token. No PAT, signing key, or other repository secret is needed.

## Build the candidate

Use the accepted source revision. Update `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and their two lockfiles as appropriate, verify them, and update `CHANGELOG.md` and `RELEASE_NOTES.md`. Push `main` and an annotated tag for the same exact commit. Dispatch from `main`. The workflow uses the packaging script from the dispatched `main` commit and builds the app from the existing tag, which must be in the history of `main`.

```powershell
gh workflow run windows-preview.yml --ref main -f mode=candidate -f tag=v0.3.0
gh run list --workflow windows-preview.yml --limit 10
```

Use the run ID for `candidate v0.3.0`. `gh run watch <run-id> --exit-status` waits for success or failure. The candidate job tests and builds on Windows x64, then uploads the unsigned installer, `SHA256SUMS.txt`, source/notices archive, release notes, and provenance manifest as an Actions artifact. This is **not** a GitHub Release. Artifacts are retained for 14 days; if one expires, build another candidate and test that new installer.

## Test and publish the same files

```powershell
$runId = Read-Host 'Candidate run ID'
gh run watch $runId --exit-status
if ($LASTEXITCODE -ne 0) { throw 'Candidate did not pass.' }
$folder = Join-Path $env:TEMP "velnaru-candidate-$runId"
$attempt = gh api "repos/Frontloxian/velnaru/actions/runs/$runId" --jq '.run_attempt'
if ($LASTEXITCODE -ne 0) { throw 'Could not read the candidate attempt.' }
gh run download $runId --name "velnaru-v0.3.0-candidate-$attempt" --dir $folder
if ($LASTEXITCODE -ne 0) { throw 'Download failed.' }
$installer = Get-ChildItem $folder -Recurse -File -Filter 'Velnaru_0.3.0_x64-setup.exe' | Select-Object -First 1
if (!$installer) { throw 'Installer not found.' }
$testedHash = (Get-FileHash -LiteralPath $installer.FullName -Algorithm SHA256).Hash
$installer.FullName
$testedHash
```

Test that installer before approving publication: close the dev app, install and launch the preview, verify the GitHub and Archive pickers, confirm direct download still works, and check the update from 0.2.0 if installed. Use the newest artifact for the run if it was rerun, or start a fresh candidate run. Do not change Windows security settings to run an unsigned build.

In the same PowerShell window, only after the installer checks pass:

```powershell
gh workflow run windows-preview.yml --ref main -f mode=publish -f tag=v0.3.0 -f "candidate_run=$runId" -f "tested_sha256=$testedHash"
gh run list --workflow windows-preview.yml --limit 10
```

Watch the `publish v0.3.0` run. It validates the live remote tag, the candidate run and hashes (including the tested installer hash), then publishes the existing tag as a GitHub pre-release. It neither rebuilds nor replaces a published release. Verify the GitHub Releases page has the installer, checksum, and matching source/notices archive. There is no in-app updater to test yet. If publication fails after GitHub created a draft, inspect the failure and draft before retrying; don't move the tag or delete a public release to retry.

The packager verifies registry archives against their lockfiles and checks the reviewed NSIS and NSIS plug-in versions and source archive hashes. If the build toolchain changes those inputs, update and reverify the notices and source packaging before publishing.
