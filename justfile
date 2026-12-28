set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command"]

# List the commands
default:
    @just --list

# Everything a pull request must pass
check: fmt clippy test deny

fmt:
    cargo fmt --all --check

clippy:
    cargo clippy --workspace --all-targets --locked -- -D warnings

test: conpty
    cargo nextest run --workspace --locked --no-fail-fast

# Put Microsoft's console host beside the programs
[windows]
conpty:
    ./scripts/conpty.ps1

[unix]
conpty:

# One system at a time. Together, cargo-deny also counts what GPUI needs on a Linux desktop, which
# is in neither build.
deny:
    cargo deny --locked --target x86_64-pc-windows-msvc check
    cargo deny --locked --target x86_64-unknown-linux-gnu check

# Build the release program and check its size against limit P1
[windows]
size: conpty
    cargo build --release --locked -p warsha-app --target-dir target
    ./scripts/size.ps1

# Measure the release program and compare it with Windows Terminal. Takes some minutes
[windows]
bench *arguments: size
    ./scripts/bench.ps1 {{arguments}}
