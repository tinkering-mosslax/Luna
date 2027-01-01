# Embedded in Luna, invoked by Windows via /bin/bash -c with the approved
# snapshot as cwd. No chat input is passed to this script.
set -euo pipefail
export PATH="$HOME/.cargo/bin:/usr/bin:/bin"
unset BASH_ENV ENV TAURI_CONFIG LUNA_ISOLATED_PROFILE LUNA_GOOGLE_CLIENTS LUNA_CHAT_BUILD_WORKTREE
cache_key=${1:?Luna must supply a scoped build cache key}
[[ $cache_key =~ ^[0-9a-f]{64}$ ]] || { printf 'Invalid Luna build cache key.\n' >&2; exit 2; }
approved=$(pwd -P)
job=$(dirname -- "$approved")
export XDG_CONFIG_HOME="$job/test-profile"
CARGO=("$HOME/.cargo/bin/cargo")
if [[ ! -x ${CARGO[0]} ]]; then
    printf 'Rust is not available in the existing Ubuntu build environment.\n' >&2
    exit 2
fi
# This is generated output, not reviewed source. Only this worktree and recipe
# can reuse it. A release and its packaging share the lock, not just each Cargo call.
umask 077
private_dir() {
    if [[ -L $1 ]] || ! mkdir -p -- "$1" || [[ ! -d $1 || ! -O $1 ]]; then
        printf 'Cannot use Luna build cache directory: %s\n' "$1" >&2
        exit 2
    fi
}
private_dir "$HOME/.cache"
cache_home="$HOME/.cache/luna-chat-build"
private_dir "$cache_home"
chmod 700 -- "$cache_home"
cache="$cache_home/$cache_key"
private_dir "$cache"
lock="$cache/build.lock"
if [[ -L $lock || ( -e $lock && ! -f $lock ) ]]; then
    printf 'Invalid Luna build cache lock.\n' >&2
    exit 2
fi
# The recipe alone keeps the lock. Never hand it to the pipe watcher or a compiler.
# On Luna's exit, the recipe kills the active step group before releasing the lock.
running=
starting=no
on_close() {
    trap '' TERM
    local group=$running tries=0
    if [[ $starting == yes && $! != "$watcher" ]]; then group=$!; fi
    if [[ -n $group ]]; then
        kill -TERM -- "-$group" 2>/dev/null || true
        while kill -0 -- "-$group" 2>/dev/null && (( tries < 20 )); do
            sleep 0.1 9>&-
            tries=$((tries + 1))
        done
        kill -KILL -- "-$group" 2>/dev/null || true
        wait "$group" 2>/dev/null || true
    fi
    printf '\nLuna closed, so this build stopped.\n'
    exit 143
}
trap on_close TERM

# Luna holds the other end of this input and never writes to it, even while waiting for the cache.
exec 3<&0 </dev/null
rm -f -- "$job/step.pid"
(
    read -r -u 3 _ || true
    kill -TERM $$ || true
) &
watcher=$!
scratch=
cleanup() {
    kill "$watcher" 2>/dev/null || true
    if [[ -n $scratch ]]; then rm -rf -- "$scratch"; fi
}
trap cleanup EXIT
exec 3<&-

phase() {
    printf '%s\n' "$1" > "$job/phase.next"
    mv -f "$job/phase.next" "$job/phase.txt"
}

exec 9>>"$lock"
phase cache
deadline=$((SECONDS + 15))
until flock -n -E 75 9; do
    if (( $? != 75 )); then
        printf 'The Luna build cache could not be locked. No build started.\n' >&2
        exit 2
    fi
    if (( SECONDS >= deadline )); then
        printf 'Another build still holds the Luna build cache. No build started.\n' >&2
        exit 75
    fi
    sleep 0.25 9>&-
done
windows_target="$cache/windows-target"
test_target="$cache/test-target"
private_dir "$windows_target"
private_dir "$test_target"
printf 'Using this project’s build cache: %s\n' "$cache"

# Run each step as its own process group and keep the recipe's lock out of its descendants.
step() {
    starting=yes
    set -m
    "$@" 9>&- &
    running=$!
    starting=no
    set +m
    printf '%s\n' "$running" > "$job/step.pid"
    wait "$running"
    running=
}
# Compile the exact reviewed bytes from a private, neutral path. Rust remapping
# does not cover every embedded directory (for example CARGO_MANIFEST_DIR).
# Logs and artifacts still belong to this update; the source copy is disposable.
# The path and the flags below stay the same from build to build: Cargo recompiles every
# library when they change. The cache lock keeps another build out of this folder.
scratch="/tmp/luna-build.$cache_key"
rm -rf -- "$scratch"
mkdir -m 700 -- "$scratch"
# (new file times, so Cargo never takes changed source for what it built before)
step cp -R --no-dereference --preserve=mode -- "$approved" "$scratch/source"
cd -- "$scratch/source/src-tauri"
unset RUSTFLAGS
export CARGO_ENCODED_RUSTFLAGS
CARGO_ENCODED_RUSTFLAGS=$(printf '%s\037%s\037%s\037%s\037%s\037%s' \
    --remap-path-prefix "$scratch/source=/luna-build" \
    --remap-path-prefix "$HOME=/build" \
    --remap-path-prefix "$(dirname -- "$job")=/luna-verification")

# Always compile the normal configuration. Don't forward development opt-ins
# or accept feature flags from Chat.
phase clippy
printf 'Windows Clippy\n'
step "${CARGO[@]}" clippy -j 5 --offline --locked --target x86_64-pc-windows-gnu --target-dir "$windows_target" --lib --bins --tests
phase tests
printf '\nRust tests\n'
step "${CARGO[@]}" test -j 5 --offline --locked --target-dir "$test_target"
windows_tests() {
    "${CARGO[@]}" test --no-run --message-format=json-render-diagnostics -j 5 --offline --locked --target x86_64-pc-windows-gnu --target-dir "$windows_target" --lib |
        bash ../tools/windows-tests.sh "$job/windows-tests"
}
if [[ -f ../tools/windows-tests.sh ]]; then
    printf '\nWindows-only Rust tests\n'
    step windows_tests
else
    printf '\nThis worktree has no native Windows test runner.\n'
fi
phase build
printf '\nWindows release build\n'
step "${CARGO[@]}" build -j 5 --release --offline --locked --target x86_64-pc-windows-gnu --target-dir "$windows_target"
phase package
artifacts="$windows_target/x86_64-pc-windows-gnu/release"
mkdir "$job/preview"
cp "$artifacts/luna.exe" "$job/preview/Luna.exe"
cp "$artifacts/WebView2Loader.dll" ../ui/fonts/*-OFL.txt "$job/preview/"
(cd "$job/preview" && sha256sum Luna.exe WebView2Loader.dll > SHA256SUMS)
printf '\nBuild and Rust checks passed. Browser tests were not run.\n'
