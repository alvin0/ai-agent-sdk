"""Check normal and build dependencies of the standalone Rust SDK on its seven supported targets."""
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib


# wasm32 belongs to the TypeScript binding and is outside this standalone SDK check.
TARGETS = [f'{cpu}-{platform}'
           for platform in ('unknown-linux-gnu', 'unknown-linux-musl', 'apple-darwin')
           for cpu in ('x86_64', 'aarch64')] + ['x86_64-pc-windows-msvc']
FORBIDDEN = re.compile(r'^(?:napi.*|wasm-bindgen.*|js-sys|web-sys|node-.*|deno_.*|v8|rusty_v8|boa_.*|swc_.*|neon)$')
HOST = 'ai-agent-sdk'
ENGINE = 'code-mode-quickjs'


def graph(project, flags, target):
    command = ['cargo', 'tree', '--locked', '-e', 'normal,build', '--target', target,
               '--prefix', 'none', '--format', '{p}', *flags]
    return subprocess.check_output(command, cwd=project, text=True)


def verify(project, flags, engine):
    trees = []
    for target in TARGETS:
        output = graph(project, flags, target)
        trees.append(output)
        names = {line.split()[0] for line in output.splitlines() if line.strip()}
        for name in sorted(names):
            if FORBIDDEN.fullmatch(name) or (name.startswith('rquickjs') and not engine):
                raise ValueError(f'Forbidden dependency {name} for {project} on {target} {flags}')
        if engine and 'rquickjs' not in names:
            raise ValueError(f'Missing requested engine for {project} on {target} {flags}')
    return '\n'.join(trees)


def check_consumer(path, host):
    original = (path / 'Cargo.toml').read_text()
    dependency = tomllib.loads(original)['dependencies'][HOST]
    features = tomllib.loads((host / 'Cargo.toml').read_text())['features']
    verify(path, [], ENGINE in dependency.get('features', []))
    # Retain the independent workspace and lock. Replace just its fixed feature list with selectable forwards.
    with tempfile.TemporaryDirectory() as temporary:
        project = Path(temporary)
        (project / 'src').mkdir()
        (project / 'src/lib.rs').touch()
        (project / 'benches').mkdir()
        (project / 'benches/product.rs').touch()
        shutil.copyfile(path / 'Cargo.lock', project / 'Cargo.lock')
        manifest, count = re.subn(r'^ai-agent-sdk = .*$', f'ai-agent-sdk = {{ path = "{host.as_posix()}" }}',
                                  original, flags=re.MULTILINE)
        if count != 1 or set(dependency) != {'path', 'features'}:
            raise ValueError('Expected a single consumer path dependency with fixed features')
        manifest += '\n[features]\n'
        for name in sorted(features.keys() - {'default'}):
            manifest += f'{name} = ["{HOST}/{name}"]\n'
        (project / 'Cargo.toml').write_text(manifest)
        for feature in sorted(features):
            flags = [] if feature == 'default' else ['--no-default-features', '--features', feature]
            verify(project, flags, feature == ENGINE)


def self_test():
    for table in ['dependencies', 'build-dependencies']:
        with tempfile.TemporaryDirectory() as temporary:
            project = Path(temporary)
            for path, name in [(project, 'app'), (project / 'dep', 'node-planted')]:
                (path / 'src').mkdir(parents=True)
                (path / 'src/lib.rs').touch()
                (path / 'Cargo.toml').write_text(f'[package]\nname = "{name}"\nversion = "1.0.0"\nedition = "2024"\n')
            with (project / 'Cargo.toml').open('a') as manifest:
                manifest.write(f'[{table}]\nnode-planted = {{ path = "dep" }}\n')
            (project / 'build.rs').write_text('fn main() {}\n')
            subprocess.run(['cargo', 'generate-lockfile', '--offline'], cwd=project, check=True)
            try:
                verify(project, [], False)
            except ValueError as error:
                if 'Forbidden dependency node-planted' not in str(error):
                    raise
                print(f'Rejected planted {table} entry')
            else:
                raise AssertionError(f'Accepted planted {table} entry')


if __name__ == '__main__':
    self_test()
    if sys.argv[1:] != ['--self-test']:
        consumer = Path(sys.argv[1]).resolve()
        check_consumer(consumer, consumer.parent / 'host')
        print('Checked consumer defaults, configured features and individual host features on seven Rust targets.')
