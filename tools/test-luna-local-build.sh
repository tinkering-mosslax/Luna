#!/usr/bin/env bash
# Offline recipe regression: use a fake Cargo and disposable source/artifacts.
set -euo pipefail
repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
base=${1:?supply a directory for disposable test fixtures}
base=$(cd -- "$base" && pwd)
fixture=$(mktemp -d "$base/fake-chat-build.XXXXXXXX")
trap 'rm -rf -- "$fixture"' EXIT
mkdir -p "$fixture/home/.cargo/bin"
export HOME="$fixture/home"
export FAKE_TRACE="$fixture/cargo.log"
export FAKE_TARGETS="$fixture/targets.log"
export FAKE_SOURCE_PATHS="$fixture/source-paths.log"
export FAKE_COMPILER="$fixture/compiler.log"
# Git Bash has no flock; model its return for recipe tests. On Linux normally use
# the real tool, unless a locked-cache failure is deliberately simulated.
real_flock=$(command -v flock || true)
export FAKE_REAL_FLOCK="$real_flock"
cat > "$HOME/.cargo/bin/flock" <<'LOCK'
#!/usr/bin/env bash
set -eu
[[ $* == '-n -E 75 9' ]]
if [[ ${FAKE_LOCKED-} == yes ]]; then exit 75; fi
if [[ ${FAKE_LOCKED-} == once && ! -e $HOME/lock-was-busy ]]; then
    : > "$HOME/lock-was-busy"
    exit 75
fi
[[ ${FAKE_LOCKED-} != error ]] || exit 1
if [[ -n $FAKE_REAL_FLOCK ]]; then exec "$FAKE_REAL_FLOCK" "$@"; fi
: >&9
LOCK
chmod +x "$HOME/.cargo/bin/flock"
cat > "$HOME/.cargo/bin/cargo" <<'FAKE'
#!/usr/bin/env bash
set -eu
if ( : >&9 ) 2>/dev/null; then printf 'Cargo inherited the build cache lock\n' >&2; exit 1; fi
printf '%s\n' "$1" >> "$FAKE_TRACE"
[[ -z ${LUNA_GOOGLE_CLIENTS+x} && -z ${LUNA_CHAT_BUILD_WORKTREE+x} ]]
[[ $PWD == /tmp/luna-build.*/source/src-tauri ]]
printf '%s\n' "${PWD%/source/src-tauri}" >> "$FAKE_SOURCE_PATHS"
printf '%s %s\n' "$PWD" "$CARGO_ENCODED_RUSTFLAGS" >> "$FAKE_COMPILER"
job=${XDG_CONFIG_HOME%/test-profile}
[[ $(<approved.txt) == "$(<"$job/source/src-tauri/approved.txt")" ]]
[[ ! -e leftover.txt ]]
[[ $CARGO_ENCODED_RUSTFLAGS == *"${PWD%/src-tauri}=/luna-build"* ]]
case "$1" in
    clippy|build) [[ $(<"$job/phase.txt") == "$1" ]] ;;
    test) [[ $(<"$job/phase.txt") == tests ]] ;;
esac
[[ " $* " == *' --offline '* && " $* " == *' --locked '* ]]
[[ " $* " != *' --features '* ]]
step=$1
native=no
[[ " $* " != *' --no-run '* ]] || native=yes
shift
while [[ $# -gt 1 && $1 != --target-dir ]]; do shift; done
[[ $1 = --target-dir && -n $2 ]]
printf '%s %s\n' "$step" "$2" >> "$FAKE_TARGETS"
[[ ${FAKE_FAILURE-} != "$step" ]] || exit 77
if [[ $step == "${FAKE_HANG-}" ]]; then sleep 30 & wait $!; fi
if [[ $native == yes ]]; then
    d=$2/x86_64-pc-windows-gnu/debug
    mkdir -p "$d/deps"
    printf 'fake WebView2 loader\n' > "$d/WebView2Loader.dll"
    printf '#!/usr/bin/env bash\n[[ -d $LUNA_ISOLATED_PROFILE && -f WebView2Loader.dll ]] || exit 3\necho "test result: ok. %s passed; 0 failed"\n' "${FAKE_WINDOWS_TESTS-4}" > "$d/deps/luna_lib-1.exe"
    printf '{"reason":"compiler-artifact","target":{"name":"luna_lib","test":true},"executable":"%s"}\n' "$d/deps/luna_lib-1.exe"
fi
if [[ $step == build ]]; then
    d=$2/x86_64-pc-windows-gnu/release
    mkdir -p "$d"
    printf 'fake Luna artifact for %s built in %s\n' "$(<approved.txt)" "$PWD" > "$d/luna.exe"
    printf 'fake WebView2 loader\n' > "$d/WebView2Loader.dll"
fi
FAKE
chmod +x "$HOME/.cargo/bin/cargo"

printf -v key '%064d' 1
printf -v another_key '%064d' 2
run_recipe() {
    local job=$fixture/$1
    mkdir -p "$job/source/src-tauri" "$job/source/ui/fonts"
    printf 'fake font notice\n' > "$job/source/ui/fonts/Font-OFL.txt"
    mkdir -p "$job/source/tools"
    printf '%s\n' "$1" > "$job/source/src-tauri/approved.txt"
    printf '[features]\n' > "$job/source/src-tauri/Cargo.toml"
    if [[ ${FAKE_STABLE-} != yes ]]; then
        printf 'google-preview = []\n' >> "$job/source/src-tauri/Cargo.toml"
        cp "$repo/tools/windows-tests.sh" "$job/source/tools/"
    fi
    # Luna holds the build's input open for as long as she runs
    (cd "$job/source" && LUNA_GOOGLE_CLIENTS=fake LUNA_CHAT_BUILD_WORKTREE=fake bash "$repo/src-tauri/src/luna_local_build.sh" "${2:-$key}" < <(exec sleep "${LUNA_RUNS-120}" 2>/dev/null))
}

run_recipe success
cmp "$FAKE_TRACE" <(printf 'clippy\ntest\ntest\nbuild\n')
[[ ! -e $fixture/success/windows-tests ]]
(cd "$fixture/success/preview" && sha256sum -c SHA256SUMS && test -f Font-OFL.txt)
grep -F 'fake Luna artifact for success built in /tmp/luna-build.' "$fixture/success/preview/Luna.exe"
if grep -F "$fixture" "$fixture/success/preview/Luna.exe"; then exit 1; fi
mv "$FAKE_TARGETS" "$fixture/first-targets.log"
mv "$FAKE_COMPILER" "$fixture/first-compiler.log"
: > "$FAKE_TRACE"
FAKE_STABLE=yes run_recipe stable "$another_key"
cmp "$FAKE_TRACE" <(printf 'clippy\ntest\nbuild\n')
(cd "$fixture/stable/preview" && sha256sum -c SHA256SUMS)
: > "$FAKE_TARGETS"
: > "$FAKE_TRACE"
: > "$FAKE_COMPILER"
# (left by a build that was killed: the next one starts from a clean copy all the same)
mkdir -p "/tmp/luna-build.$key/source/src-tauri"
printf 'left over\n' > "/tmp/luna-build.$key/source/src-tauri/leftover.txt"
run_recipe warm
# Cargo recompiles every library when its flags change, so they must not differ between builds.
cmp "$FAKE_COMPILER" "$fixture/first-compiler.log"
cmp "$FAKE_TRACE" <(printf 'clippy\ntest\ntest\nbuild\n')
cmp "$FAKE_TARGETS" "$fixture/first-targets.log"
(cd "$fixture/success/preview" && sha256sum -c SHA256SUMS)
(cd "$fixture/warm/preview" && sha256sum -c SHA256SUMS)
if cmp -s "$fixture/success/preview/Luna.exe" "$fixture/warm/preview/Luna.exe"; then
    printf 'Expected a new preview from the new source copy\n' >&2
    exit 1
fi
: > "$FAKE_TARGETS"
run_recipe different "$another_key"
grep -F "$another_key/windows-target" "$FAKE_TARGETS" >/dev/null
grep -F "$another_key/test-target" "$FAKE_TARGETS" >/dev/null
if grep -F "$key/" "$FAKE_TARGETS"; then exit 1; fi
: > "$FAKE_TRACE"
if FAKE_FAILURE=test run_recipe fail; then printf 'Expected test failure\n' >&2; exit 1; fi
cmp "$FAKE_TRACE" <(printf 'clippy\ntest\n')
[[ ! -e $fixture/fail/preview ]]
[[ $(<"$fixture/fail/phase.txt") == tests && $(<"$fixture/success/phase.txt") == package ]]
if FAKE_WINDOWS_TESTS=0 run_recipe untested; then printf 'Expected a build with no Windows test run to fail\n' >&2; exit 1; fi
[[ ! -e $fixture/untested/preview ]]
# Luna ends during a step: the build and everything it started ends with her
: > "$FAKE_TRACE"
SECONDS=0
if LUNA_RUNS=2 FAKE_HANG=clippy run_recipe abandoned; then printf 'Expected the build to stop with Luna\n' >&2; exit 1; fi
(( SECONDS < 20 )) || { printf 'The abandoned build carried on for %s s\n' "$SECONDS" >&2; exit 1; }
cmp "$FAKE_TRACE" <(printf 'clippy\n')
[[ ! -e $fixture/abandoned/preview ]]
# A retry may reach WSL before the old recipe finishes cleaning up. Wait for the cache,
# then run the normal checks without starting a second concurrent build.
: > "$FAKE_TRACE"
FAKE_LOCKED=once run_recipe retry
cmp "$FAKE_TRACE" <(printf 'clippy\ntest\ntest\nbuild\n')
(cd "$fixture/retry/preview" && sha256sum -c SHA256SUMS)
: > "$FAKE_TRACE"
if FAKE_LOCKED=error run_recipe locked; then printf 'Expected lock error refusal\n' >&2; exit 1; fi
if LUNA_RUNS=2 FAKE_LOCKED=yes run_recipe waiting; then printf 'Expected the cache wait to stop with Luna\n' >&2; exit 1; fi
[[ $(<"$fixture/waiting/phase.txt") == cache && ! -e $fixture/waiting/preview ]]
if run_recipe invalid ../not-a-key; then printf 'Expected invalid cache key refusal\n' >&2; exit 1; fi
[[ ! -s $FAKE_TRACE && ! -e $fixture/locked/preview && ! -e $fixture/invalid/preview ]]
while IFS= read -r scratch; do
    [[ ! -e $scratch ]] || { printf 'Temporary source remained: %s\n' "$scratch" >&2; exit 1; }
done < "$FAKE_SOURCE_PATHS"
printf 'PASS: builds reviewed source from a neutral path, cleans up on success and interruption, reuses only the scoped cache, and does not package a failed or blocked build.\n'
