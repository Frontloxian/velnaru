# Publish a tested candidate without rebuilding it. Run only from the publish job.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$repo = $env:GITHUB_REPOSITORY
$tag = $env:PREVIEW_TAG
$runId = $env:CANDIDATE_RUN_ID
$testedHash = $env:TESTED_SHA256
if ($tag -cnotmatch '^v[0-9]+\.[0-9]+\.[0-9]+$' -or $tag -in 'v0.2.0', 'v0.2.1') { throw 'This is not an eligible preview tag.' }
if ($runId -notmatch '^[1-9][0-9]+$' -or $testedHash -notmatch '^[0-9a-fA-F]{64}$') { throw 'Provide the candidate run ID and the tested installer SHA-256.' }

$run = gh api "repos/$repo/actions/runs/$runId" | ConvertFrom-Json
if ($run.event -ne 'workflow_dispatch' -or $run.conclusion -ne 'success' -or $run.head_branch -ne 'main' -or
    ($run.path -split '@', 2)[0] -ne '.github/workflows/windows-preview.yml' -or $run.display_title -cne "candidate $tag") {
    throw 'The supplied run is not a successful Windows preview candidate for this tag.'
}

# Match the public tag against the candidate workflow's immutable commit.
$tagRef = "refs/tags/$tag"
$refs = @{}
$lines = git ls-remote "https://github.com/$repo.git" $tagRef "$tagRef^{}"
foreach ($line in $lines) {
    $sha, $ref = $line -split "`t", 2
    $refs[$ref] = $sha
}
$tagCommit = $refs["$tagRef^{}"]
if (!$tagCommit) { $tagCommit = $refs[$tagRef] }
if (!$tagCommit -or $tagCommit -ne $run.head_sha) { throw 'The remote tag no longer points at the candidate commit.' }

$directory = Join-Path $env:RUNNER_TEMP 'velnaru-candidate'
gh run download $runId --repo $repo --name "velnaru-$tag-candidate-$($run.run_attempt)" --dir $directory
$manifest = Get-Content -LiteralPath (Join-Path $directory 'candidate.json') -Raw | ConvertFrom-Json
if ($manifest.repository -cne $repo -or $manifest.tag -cne $tag -or $manifest.commit -ne $tagCommit -or
    $manifest.run_id -ne $runId -or $manifest.run_attempt -ne [string]$run.run_attempt) {
    throw 'Candidate manifest does not match the selected run, tag and commit.'
}

$version = $tag.Substring(1)
$installer = "Velnaru_${version}_x64-setup.exe"
$source = "Velnaru_${version}_source-and-notices.zip"
$sums = 'SHA256SUMS.txt'
$notes = 'release-notes.md'
$files = $installer, $source, $sums, $notes
$digests = @{}
foreach ($property in $manifest.sha256.PSObject.Properties) { $digests[$property.Name] = $property.Value }
if ($digests.Count -ne $files.Count) { throw 'Unexpected candidate file inventory.' }
foreach ($name in $files) {
    $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $directory $name)).Hash
    if ($actual -ne $digests[$name]) { throw "Candidate digest mismatch: $name" }
}
if ($testedHash -ne $digests[$installer]) { throw 'The tested installer hash does not match the selected candidate.' }

# gh creates a draft while uploading, then makes it public after the uploads succeed.
# Never replace or delete an existing public release or create a tag implicitly.
gh release create $tag (Join-Path $directory $installer) (Join-Path $directory $source) (Join-Path $directory $sums) `
    --repo $repo --verify-tag --prerelease --latest=false `
    --title "Velnaru $version - Windows Preview" --notes-file (Join-Path $directory $notes)
