"""Package a CI-built Velnaru preview; does not upload or publish anything."""
import base64
from concurrent.futures import ThreadPoolExecutor
import hashlib
from io import BytesIO
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tomllib
import time
from urllib.request import Request, urlopen
from zipfile import ZIP_DEFLATED, ZipFile


def command(*args):
    return subprocess.check_output(args)


def sha256(path):
    with path.open('rb') as handle:
        return hashlib.file_digest(handle, 'sha256').hexdigest()


def fetch(url, path):
    request = Request(url, headers={'User-Agent': 'Velnaru-release-packager'})
    for attempt in range(3):
        try:
            with urlopen(request, timeout=45) as response, path.open('wb') as handle:
                shutil.copyfileobj(response, handle)
            return
        except OSError:
            if attempt == 2:
                raise
            time.sleep(2 ** attempt)


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def package_source(tag, commit, version, installer_hash, out, scratch):
    cargo = json.loads(command('cargo', 'metadata', '--locked', '--manifest-path',
                               'src-tauri/Cargo.toml', '--format-version', '1',
                               '--filter-platform', 'x86_64-pc-windows-msvc'))
    lock = tomllib.loads(command('git', 'show', f'{commit}:src-tauri/Cargo.lock').decode())
    checksums = {(p['name'], p['version']): p['checksum'] for p in lock['package'] if 'checksum' in p}
    npm = json.loads(command('git', 'show', f'{commit}:package-lock.json'))['packages']
    installed = [(name, p) for name, p in npm.items() if name and (Path(name) / 'package.json').is_file()]
    notice = re.compile(r'^(licen[sc]e|copying|copyright|notice|third[-_ ]party|authors|unlicense|legal)([._-]|$)', re.I)

    nsis = Path(os.environ['LOCALAPPDATA']) / 'tauri' / 'NSIS-3.13'
    plugin = nsis.parent / 'NSIS-plugins' / 'nsis_tauri_utils-0.6.1'
    generated = Path('src-tauri/target/release/nsis/x64/installer.nsi').read_text(encoding='utf-8-sig')
    check('nsis_tauri_utils-0.6.1' in generated and '"downloadBootstrapper"' in generated,
          'Unexpected NSIS plugin or WebView2 packaging mode; review the source and notices list.')
    check('3.13' in command(str(nsis / 'makensis.exe'), '/VERSION').decode(errors='replace'),
          'Unexpected NSIS version; review the source and notices list.')
    check(sha256(plugin / 'Plugins/x86-unicode/nsis_tauri_utils.dll') ==
          'fc918620b9b0cf5166bf2d341e961c60a10b27161f668225e6bff41e5371a8b9',
          'NSIS plugin hash differs from the reviewed upstream binary.')
    installer_sources = {
        'nsis-3.13-src.tar.bz2': (
            'https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13-src.tar.bz2',
            'a8ffe024602d46b6d766f9e1ce30c324ad2a24daeacd3efc2642d436a0c157ac'),
        'nsis-tauri-utils-0.6.1.zip': (
            'https://codeload.github.com/tauri-apps/nsis-tauri-utils/zip/refs/tags/nsis_tauri_utils-v0.6.1',
            '7c09dc6a7a4308756bd988ce0ee8333d8d345917727c8e6bc8ce4c43d1e7402b'),
    }

    def fetch_npm(item):
        name, p = item
        path = scratch / (name.removeprefix('node_modules/').replace('/', '_') + '-' + p['version'] + '.tgz')
        url = p['resolved']
        check(url.startswith('https://registry.npmjs.org/'), f'Unexpected npm registry: {name}')
        fetch(url, path)
        algorithm, expected = p['integrity'].split('-', 1)
        actual = base64.b64encode(hashlib.new(algorithm, path.read_bytes()).digest()).decode()
        check(actual == expected, f'npm archive integrity failure: {name}')
        return path

    for name, (url, expected) in installer_sources.items():
        fetch(url, scratch / name)
        check(sha256(scratch / name) == expected, f'Installer source archive integrity failure: {name}')
    with ThreadPoolExecutor(max_workers=8) as pool:
        npm_archives = list(pool.map(fetch_npm, [(n, p) for n, p in installed if not (p.get('os') or p.get('cpu'))]))
    inventory = ['ecosystem\tname\tversion\tlicense\tsource']
    result = out / f'Velnaru_{version}_source-and-notices.zip'
    with ZipFile(result, 'x', ZIP_DEFLATED, strict_timestamps=False) as archive:
        with ZipFile(BytesIO(command('git', 'archive', '--format=zip', commit))) as project:
            for name in project.namelist():
                if not name.endswith('/'):
                    archive.writestr('project/' + name, project.read(name))
        for p in sorted(cargo['packages'], key=lambda p: (p['name'], p['version'])):
            if not p['source']:
                continue
            name, ver = p['name'], p['version']
            prefix = f'{name}-{ver}'
            folder = Path(p['manifest_path']).parent
            crate = folder.parents[2] / 'cache' / folder.parent.name / (prefix + '.crate')
            check(sha256(crate) == checksums[name, ver], f'Crate archive integrity failure: {prefix}')
            archive.write(crate, 'dependency-source/cargo/' + crate.name)
            for path in sorted(folder.iterdir()):
                if path.is_file() and (notice.match(path.name) or p.get('license_file') == path.name):
                    archive.write(path, f'notices/cargo/{prefix}/{path.name}')
            inventory.append(f'cargo\t{name}\t{ver}\t{p["license"] or "see package"}\thttps://crates.io/crates/{name}/{ver}')
        for path in npm_archives:
            archive.write(path, 'dependency-source/npm/' + path.name)
        for name, p in installed:
            folder = Path(name)
            package = json.loads((folder / 'package.json').read_bytes())
            name, ver = package['name'], p['version']
            check(package['version'] == ver, f'Installed npm version does not match lock: {name}')
            for path in sorted(folder.iterdir()):
                if path.is_file() and notice.match(path.name):
                    archive.write(path, f'notices/npm/{name}/{ver}/{path.name}')
            inventory.append(f'npm\t{name}\t{ver}\t{package.get("license", "see package")}\t{p["resolved"]}')
        for name in installer_sources:
            archive.write(scratch / name, 'dependency-source/installer/' + name)
        archive.write(nsis / 'COPYING', 'notices/nsis-3.13/COPYING')
        for name in ('LICENSE_APACHE-2.0', 'LICENSE_MIT'):
            archive.write(plugin / name, f'notices/nsis-tauri-utils-0.6.1/{name}')
        archive.writestr('DEPENDENCIES.tsv', '\n'.join(inventory) + '\n')
        archive.writestr('README.md', f'''# Velnaru {version}: source and notices

Tag: `{tag}`. Source commit: `{commit}`. Installer SHA-256: `{installer_hash}`.

- `project/` contains the tagged GPL-3.0 project source, license, lockfiles and build instructions. Build using the Windows prerequisites in `project/README.md`, then `npm.cmd ci` and `npm.cmd run tauri build -- --bundles nsis -- --locked`.
- `dependency-source/` includes original registry source archives for the Windows Cargo resolution and installed JS packages (native npm tools are referenced by the lockfile), plus NSIS 3.13 and Tauri's NSIS utilities 0.6.1 upstream source. See `DEPENDENCIES.tsv` and `notices/`. This is not an offline build environment or a byte-reproducibility claim.
- The installer can download Microsoft's WebView2 bootstrapper if needed. The Microsoft runtime is not part of this source archive and is not embedded in the installer.
''')
    with ZipFile(result) as archive:
        check(archive.testzip() is None, 'Source archive integrity check failed.')
    return result


def main():
    tag = os.environ['PREVIEW_TAG']
    check(re.fullmatch(r'v\d+\.\d+\.\d+', tag, re.ASCII), 'Invalid preview tag.')
    version = tag[1:]
    repo = os.environ['GITHUB_REPOSITORY']
    commit = command('git', 'rev-parse', 'HEAD').decode().strip()
    check(commit == command('git', 'rev-parse', f'refs/tags/{tag}^{{commit}}').decode().strip(), 'Not at the tag commit.')
    out = Path(os.environ['RUNNER_TEMP']) / 'velnaru-preview'
    out.mkdir()
    scratch = out.with_name('velnaru-preview-source-cache')
    scratch.mkdir(exist_ok=True)
    installer_name = f'Velnaru_{version}_x64-setup.exe'
    installer = out / installer_name
    shutil.copyfile(Path('src-tauri/target/release/bundle/nsis') / installer_name, installer)
    installer_hash = sha256(installer)
    source = package_source(tag, commit, version, installer_hash, out, scratch)
    sums = out / 'SHA256SUMS.txt'
    sums.write_text(f'{installer_hash}  {installer.name}\n{sha256(source)}  {source.name}\n', encoding='utf-8')
    notes = out / 'release-notes.md'
    notes.write_text(Path('RELEASE_NOTES.md').read_text(encoding='utf-8').rstrip() + f'''

## Windows installer and source

This Windows x64 installer is unsigned. Windows may warn or block it depending on your settings. Do not disable device protections to install it.

- Installer SHA-256: `{installer_hash}`
- [Matching source tag](https://github.com/{repo}/tree/{tag}). Download `{source.name}` for the source, licenses, and build instructions.
''', encoding='utf-8')
    (out / 'candidate.json').write_text(json.dumps({
        'repository': repo, 'tag': tag, 'commit': commit,
        'run_id': os.environ['CANDIDATE_RUN_ID'], 'run_attempt': os.environ['CANDIDATE_RUN_ATTEMPT'],
        'sha256': {p.name: sha256(p) for p in (installer, source, sums, notes)},
    }, indent=2) + '\n', encoding='utf-8')
    print(f'Packaged {tag} at {commit}: {installer_name} SHA-256 {installer_hash}')


if __name__ == '__main__':
    main()
