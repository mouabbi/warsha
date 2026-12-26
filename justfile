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

test:
    cargo nextest run --workspace --locked

deny:
    cargo deny --locked check

# Build the release program and check its size against limit P1
[windows]
size:
    cargo build --release --locked -p warsha-app --target-dir target
    ./scripts/size.ps1
