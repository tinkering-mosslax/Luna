#!/usr/bin/env bash
# Run the Rust tests that only mean something on Windows (Linux runs all the others).
#   cargo test --no-run --message-format=json-render-diagnostics --lib ... | bash windows-tests.sh <new folder>
# Works from WSL (which starts Windows programs) and from Git Bash. The folder must be on a
# Windows drive; it's removed afterwards. Tests marked `ignore` stay skipped here too.
set -euo pipefail
work=${1:?give a new folder on a Windows drive}
tests=(luna_build:: luna_build_scope:: a_saved_sign_in_is_closed_to_agents a_local_google_registration_needs_an_explicit_isolated_launch gate_rejects_new_admission an_update_goes_in_while_something_holds updating_skips_a_website_address damaged_settings_are_put_aside)

# cargo names the test program it built; Windows paths come with doubled backslashes
exe=$(sed -n 's/.*"name":"luna_lib".*"executable":"\([^"]*\)".*/\1/p' | tail -n 1)
exe=${exe//\\\\//}
[[ -n $exe && -f $exe ]] || { printf 'Cargo built no Windows test program.\n' >&2; exit 1; }
built=${exe%/debug/*}/debug
loader=$built/WebView2Loader.dll
[[ -f $loader ]] || loader=$(find "$built" -path '*x64*' -name WebView2Loader.dll | head -n 1)
[[ -f $loader ]] || { printf 'WebView2Loader.dll was not found under %s\n' "$built" >&2; exit 1; }

mkdir -- "$work"
work=$(cd -- "$work" && pwd)
trap 'cd / && rm -rf -- "$work"' EXIT
cp -- "$exe" "$work/luna-tests.exe"
cp -- "$loader" "$work/"
# Luna.exe carries this in itself; a test program doesn't, and Windows gives it older controls
cat > "$work/luna-tests.exe.manifest" <<'XML'
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
</assembly>
XML
chmod +x "$work/luna-tests.exe"
# Never the real profile, even for a test that forgets to choose its own.
export LUNA_ISOLATED_PROFILE="$work/profile" WSLENV=LUNA_ISOLATED_PROFILE/p
mkdir -- "$LUNA_ISOLATED_PROFILE"
cd -- "$work"
timeout 300 ./luna-tests.exe --test-threads=1 "${tests[@]}" < /dev/null | tee result.txt
# (a renamed test must not leave this passing with nothing run)
grep -Eq '^test result: ok\. [1-9][0-9]* passed' result.txt || { printf 'No Windows test ran.\n' >&2; exit 1; }
