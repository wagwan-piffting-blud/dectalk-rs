# Build dectalk for every shipping target and collect the results into dist/.
# The steps are shared by every engine and live in
# ..\ttsbuild\build_targets.common.ps1, which explains each option.
#
#     powershell -ExecutionPolicy Bypass -File build_targets.ps1
#     powershell -ExecutionPolicy Bypass -File build_targets.ps1 -Only linux-arm64
#     powershell -ExecutionPolicy Bypass -File build_targets.ps1 -NoMac
#     powershell -ExecutionPolicy Bypass -File build_targets.ps1 -Dist D:\drop
#     powershell -ExecutionPolicy Bypass -File build_targets.ps1 -Check
#     powershell -ExecutionPolicy Bypass -File build_targets.ps1 -NoBuild -Check   check dist/ as it is
#
# -Only takes macos-universal, windows-amd64, windows-x86, linux-amd64,
# linux-x86, linux-arm64, linux-armv7 or linux-armv6.
#
# Run it from PowerShell, not cmd.

param(
    [string]$Only = "",
    [string]$Dist = "dist",
    [string]$MacHost = "wags@192.168.1.86",
    [string]$MacPath = "",
    [switch]$NoMac,
    [switch]$Check,
    [switch]$NoBuild,
    [switch]$NoDist
)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
# .NET calls ([System.IO.File] etc.) resolve relative paths against the
# process's directory, which Set-Location leaves where the shell started
[Environment]::CurrentDirectory = $PSScriptRoot
$Root = $PSScriptRoot

# ---- per-app -----------------------------------------------------------------

$Bin = "dectalk"
$CrateDir = "dectalk-rs"
$Select = @("--bin", "dectalk")
if (-not $MacPath) { $MacPath = "/Volumes/LocalUser/Documents/dect" }
$Flags = @{ all = @(); windows = @(); linux = @() }

function Invoke-AppPre { }

function Get-AppArtifact($x, [string]$p) { return $p }

# Every run renders each phrase (or only those listed in p). {in} and {out}
# are the phrase and output files; any other {key} is $CheckPaths[key], a
# Windows path that is converted for WSL and the Mac. Phrases are written as
# raw ASCII bytes, because a BOM would be spoken.
$CheckPhrases = @(
    "The National Weather Service in Norman has issued a severe thunderstorm warning for Cleveland County until 5:45 PM CDT.",
    "[:np] Hello, I am Paul. [:nh] I am Harry. [:nf] I am Frank. [:nb] I am Betty. [:nu] I am Ursula.",
    "[:rate 350] This is fast. [:rate 120] This is slow. [:rate 180] [:tone 440,500] Back to normal.",
    "On 10/07/2026 the total was `$1,234.56; call 1-800-555-0199 or write to wx@example.gov."
)
$CheckPaths = @{}
$CheckRuns = @(
    @{ k = "11k"; a = @("-o", "{out}", "-f", "{in}") },
    @{ k = "8k";  a = @("--8k", "-o", "{out}", "-f", "{in}") }
)

# ---- end per-app -------------------------------------------------------------

. (Join-Path $PSScriptRoot "..\ttsbuild\build_targets.common.ps1")
