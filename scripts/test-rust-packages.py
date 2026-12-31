"""Test the exact contents of both distributions under a PATH without JavaScript."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tomllib

import rust_graph


ROOT = Path(__file__).resolve().parents[1]
HOST = 'ai-agent-sdk'
CORE = HOST + '-core'
PACKAGE = Path(os.environ['CARGO_TARGET_DIR']) / 'package'
VENDOR = '[patch.crates-io]\nai-agent-sdk-core = { path = "../core" }\n'


def manifest(path):
    return tomllib.loads((path / 'Cargo.toml').read_text())


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def unpack(name, destination):
    version = manifest(ROOT)['workspace']['package']['version']
    prefix = f'{name}-{version}'
    archive = PACKAGE / (prefix + '.crate')
    with tarfile.open(archive) as bundle:
        for entry in bundle:
            path = Path(entry.name).relative_to(prefix)
            require(entry.isfile(), f'Non-file in {archive}: {path}')
            require(path.parts[0] in {'src', 'Cargo.toml', 'Cargo.toml.orig', 'Cargo.lock', 'build.rs',
                                      'LICENSE', 'README.md', '.cargo_vcs_info.json'}, f'Unexpected file: {path}')
            require(not str(path).startswith('src/js_glue'), f'Unexpected binding file: {path}')
        bundle.extractall(destination.parent, filter='data')
    (destination.parent / prefix).rename(destination)
    cargo = manifest(destination)
    package = cargo['package']
    for key in ['license', 'description', 'keywords', 'rust-version']:
        require(package.get(key), f'{name} missing {key}')
    for file in ['LICENSE', 'README.md']:
        require((destination / file).read_text().strip(), f'{name} missing {file}')
    require(package['metadata']['docs']['rs'], f'{name} missing docs.rs metadata')
    return cargo


def graph(path, *flags):
    engine = 'code-mode-quickjs' in flags
    if path.name == 'consumer':
        engine = 'code-mode-quickjs' in manifest(path)['dependencies'][HOST].get('features', [])
    output = rust_graph.verify(path, flags, engine)
    require(str(ROOT) not in output, f'Found repository dependency in {path}\n{output}')
    if path.name == 'app':
        for name in ['rquickjs', 'rquickjs-core', 'rquickjs-sys']:
            included = any(line.startswith(name + ' v') for line in output.splitlines())
            require(included == engine, f'Unexpected {name} selection for {flags}\n{output}')
    for name, directory in [(HOST, 'host'), (CORE, 'core')]:
        if path.name == 'core' and name == HOST:
            continue
        require(any(line.startswith(name + ' v') and f'({path.parent / directory})' in line
                    for line in output.splitlines()), f'{name} did not resolve to its archive\n{output}')


def consumer(stage):
    destination = stage / 'rust/consumer'
    shutil.copytree(ROOT / 'rust/consumer', destination, ignore=shutil.ignore_patterns('target', '.git'))
    # The loopback client pins the public certificate outside its Cargo project.
    cert = Path('tests/fixtures/tls/localhost-cert.pem')
    (stage / cert).parent.mkdir(parents=True)
    shutil.copyfile(ROOT / cert, stage / cert)
    with (destination / 'Cargo.toml').open('a') as output:
        output.write('\n' + VENDOR)
    graph(destination)
    subprocess.run(['cargo', 'test', '--locked'], cwd=destination, check=True)


def application(stage, features):
    app = stage / 'rust/app'
    (app / 'src').mkdir(parents=True)
    (app / 'Cargo.toml').write_text("""[package]
name = "sdk-smoke"
version = "0.0.0"
edition = "2024"
publish = false
[features]
code-mode-quickjs = ["ai-agent-sdk/code-mode-quickjs"]
[dependencies]
ai-agent-sdk = { path = "../host" }
""" + VENDOR)
    (app / 'src/main.rs').write_text("""fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(feature = "code-mode-quickjs")]
    {
        use ai_agent_sdk::code_mode::{CodeModeTool, QuickJsCodeExecutor};
        let _tool = CodeModeTool::builder(QuickJsCodeExecutor::default(), 1).build()?;
    }
    let agent = ai_agent_sdk::Agent::builder("offline").model("local", "demo").build()?;
    assert_eq!(agent.definition().id, "offline");
    Ok(())
}

#[test]
fn construct_offline_agent() -> Result<(), Box<dyn std::error::Error>> {
    main()
}
""")
    # Start from the consumer's resolution, pruning only its test and benchmark dependencies.
    shutil.copyfile(stage / 'rust/consumer/Cargo.lock', app / 'Cargo.lock')
    subprocess.run(['cargo', 'tree', '--offline', '--depth', '0'], cwd=app, check=True)
    for feature in ['default', *sorted(features.keys() - {'default'})]:
        print(f'Application with {feature}', flush=True)
        selected = feature if feature == 'code-mode-quickjs' else f'{HOST}/{feature}'
        flags = [] if feature == 'default' else ['--no-default-features', '--features', selected]
        graph(app, *flags)
        command = 'run' if feature == 'default' else 'check'
        subprocess.run(['cargo', command, '--locked', *flags], cwd=app, check=True)


def export_smoke(app):
    output = os.environ.get('SDK_PACKAGE_ARTIFACT')
    if not output:
        return
    root = Path(output)
    root.mkdir()
    version = manifest(ROOT)['workspace']['package']['version']
    for name, archive in [(HOST, 'host.crate'), (CORE, 'core.crate')]:
        shutil.copyfile(PACKAGE / f'{name}-{version}.crate', root / archive)
    shutil.copyfile(ROOT / 'scripts/check-rust-clean.sh', root / 'check-rust-clean.sh')
    for relative in ('Cargo.toml', 'Cargo.lock', 'src/main.rs'):
        destination = root / 'app' / relative
        destination.parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(app / relative, destination)


def portable(core, features):
    for feature in ['', *sorted(features.keys() - {'default', 'js-glue'})]:
        print(f'Portable core with {feature or "no features"}', flush=True)
        flags = ['--no-default-features', '--features', feature]
        graph(core, *flags)
        subprocess.run(['cargo', 'check', '--locked', *flags], cwd=core, check=True)
    check = subprocess.run(['cargo', 'check', '--locked', '--features', 'js-glue', '--message-format=short'],
                           cwd=core, stderr=subprocess.PIPE, text=True)
    errors = [line for line in check.stderr.splitlines() if 'error:' in line and 'could not compile' not in line]
    require(check.returncode and len(errors) == 1 and 'js-glue feature is only available' in errors[0], check.stderr)


def main():
    stage = Path(sys.argv[1]).resolve()
    require(not stage.is_relative_to(ROOT), 'Must test outside the checkout')
    require(not shutil.which('node'), 'Node found on PATH')
    rust = stage / 'rust'
    rust.mkdir()
    core = unpack(CORE, rust / 'core')
    host = unpack(HOST, rust / 'host')
    require('path' not in host['dependencies'][CORE], 'Published host still depends on the repository core')
    require(not host['features']['default'], 'Isolate defaults before testing host features individually')
    require(host['dependencies']['rquickjs']['optional'], 'Published QuickJS dependency must be optional')
    require('dep:rquickjs' in host['features']['code-mode-quickjs'], 'Published engine feature missing')
    consumer(stage)
    application(stage, host['features'])
    portable(rust / 'core', core['features'])
    export_smoke(rust / 'app')


if __name__ == '__main__':
    main()
