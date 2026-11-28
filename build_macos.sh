#!/bin/sh
# Build dectalk for macOS as ONE universal binary (Apple silicon + Intel), sign
# it with the Developer ID and notarize it. The steps are shared by every
# engine and live in ../ttsbuild/build_macos.common.sh, which explains
# them; this file holds what is dectalk's own: its signing identity, notary
# key and checks.
# Runs on a Mac; build_targets.ps1 drives it over ssh from Windows.
#
#     sh build_macos.sh                build, sign, check both slices, notarize
#     sh build_macos.sh --no-check     skip the slice check
#     sh build_macos.sh --no-notarize  sign only
#     sh build_macos.sh --no-sign      leave the linker's ad-hoc signature

set -eu

# ---- per-app -----------------------------------------------------------------

APP=dectalk
IDENT=com.wags.dectalk
CRATE_DIR=dectalk-rs
CARGO_SEL="--bin dectalk"
TARGET_CACHE=dectalk-target
MACOS_MIN=

# By SHA-1, not name: the expiring G1 and the new G2 Developer ID Application
# certificates share a name, and codesign refuses an ambiguous one.
SIGN_ID=303D624AEF460613E64D9F807DBB15B7939369B9
NOTARY_KEY_ID=KK9ML276BX
NOTARY_ISSUER=cf1db9e5-65cc-4af6-a1a5-a6516e4b1d88
NOTARY_KEY="$HOME/Desktop/AuthKey_KK9ML276BX.p8"

app_env() { :; }

# $1 the signed universal binary, $2 the slices this Mac can run.
# The same phrases build_targets.ps1 -Check uses; both slices must agree to
# the byte.
app_check() {
    work=$(mktemp -d)
    TMPS="$TMPS $work"
    printf '%s' "The National Weather Service in Norman has issued a severe thunderstorm warning for Cleveland County until 5:45 PM CDT." > "$work/p0.txt"
    printf '%s' "[:np] Hello, I am Paul. [:nh] I am Harry. [:nf] I am Frank. [:nb] I am Betty. [:nu] I am Ursula." > "$work/p1.txt"
    printf '%s' "[:rate 350] This is fast. [:rate 120] This is slow. [:rate 180] [:tone 440,500] Back to normal." > "$work/p2.txt"
    printf '%s' "On 10/07/2026 the total was \$1,234.56; call 1-800-555-0199 or write to wx@example.gov." > "$work/p3.txt"
    fail=0
    for i in 0 1 2 3; do
        for fmt in 11k 8k; do
            flag=""
            [ $fmt = 8k ] && flag="--8k"
            for s in $2; do
                arch -$s "$1" $flag -o "$work/$s-p$i-$fmt.wav" -f "$work/p$i.txt" 2>/dev/null
            done
            if [ "$2" != "x86_64" ] && ! cmp -s "$work/arm64-p$i-$fmt.wav" "$work/x86_64-p$i-$fmt.wav"; then
                echo "p$i/$fmt: arm64 and x86_64 slices differ" >&2
                fail=1
            fi
        done
    done
    [ $fail = 0 ] || return 1
    echo "slices agree on all phrases"
}

# ---- end per-app -------------------------------------------------------------

ROOT=$(cd "$(dirname "$0")" && pwd -P)
. "$ROOT/../ttsbuild/build_macos.common.sh"
