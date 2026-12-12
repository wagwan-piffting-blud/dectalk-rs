# Build the DECTalk GUI for every shipping target and collect the installers
# into one folder.
#
#     pwsh -File build_targets.ps1
#     pwsh -File build_targets.ps1 -Only linux-arm64
#     pwsh -File build_targets.ps1 -Dist /mnt/d/drop
#     pwsh -File build_targets.ps1 -Arm64Host ""   # arm64 here: native on arm64, else qemu (slow)
#
# The dictionaries ship inside, as they do in the CLI, so there is nothing to
# install beside it.
#
# Unlike the CLI, the GUI cannot be cross-built: Tauri links each platform's
# own webview (WebView2, webkitgtk, WKWebView). So each target builds where
# that webview lives:
#
#   windows-amd64    a Windows host, cargo tauri build     NSIS setup .exe + .msi + portable .exe
#   windows-x86      a Windows host, cargo tauri build     NSIS setup .exe + .msi + portable .exe
#   linux-amd64      this host's Docker, linux/Dockerfile  .deb + .AppImage
#   linux-arm64      the Pi 5's Docker over ssh://         .deb + .AppImage
#   macos-universal  the Mac over ssh, build_macos.sh      signed, notarized .dmg
#
# The Windows targets are skipped anywhere but Windows (WiX, for the .msi,
# runs only there); CI builds them on a Windows runner (ttsbuild's
# engine.yml), as it builds each of the others on a runner of its own. The
# portable .exe is the app itself, DECTalk_<version>_<arch>-portable.exe: it
# needs nothing beside it but WebView2, which Windows 10 and 11 have.
#
# The Linux builds send dectalk-rs, gui and ttsbuild/ttsvoice/speechd as
# context (Dockerfile.dockerignore keeps the oracle captures and the original
# engine out) and bring the bundles
# back with --output, so nothing has to be synced to the Pi. The Mac sees this
# folder over NFS and writes its .dmg straight into gui/dist; it asks for the
# login keychain password (codesign needs it unlocked).

param(
    [string]$Only = "",
    [string]$Dist = "",
    [switch]$NoDist,
    [string]$Arm64Host = "wags@192.168.1.250",
    [string]$MacHost = "wags@192.168.1.86",
    [string]$MacGui = "/Users/wags/mnt/wags-desktop-documents/dect/gui"
)

$ErrorActionPreference = "Stop"
$gui = $PSScriptRoot
$root = Split-Path $gui -Parent
# the release version CI hands the build (ttsbuild/calver/SPEC.md)
. (Join-Path $root "ttsbuild/calver/gui.ps1")
$guiDist = Join-Path $gui "dist"
if (-not $Dist) { $Dist = $guiDist }
if (-not (Test-Path $Dist)) { New-Item -ItemType Directory -Path $Dist | Out-Null }
$distFull = (Resolve-Path $Dist).Path
$onArm64 = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq "Arm64"

$targets = @(
    @{ n = "windows-amd64";   note = "Windows 10/11 x64 (WebView2)"; t = "x86_64-pc-windows-msvc"; arch = "x64" },
    @{ n = "windows-x86";     note = "Windows 10/11 32-bit, or x64 (WebView2)"; t = "i686-pc-windows-msvc"; arch = "x86" },
    @{ n = "linux-amd64";     note = "64-bit Linux PC, glibc 2.35+" },
    @{ n = "linux-arm64";     note = "Raspberry Pi 4/5, 64-bit OS, glibc 2.35+" },
    @{ n = "macos-universal"; note = "Apple silicon + Intel, macOS 11+" }
)

function Collect($files) {
    foreach ($f in $files) {
        $shown = $f.Name
        if ($NoDist) {
            $shown = $f.FullName
        } else {
            Copy-Item $f.FullName (Join-Path $distFull $f.Name) -Force
        }
        $script:built += [pscustomobject]@{
            Target = $script:cur; Name = $shown; MB = [math]::Round($f.Length / 1MB, 1)
        }
    }
}

function Build-Linux($arch, $dockerHost) {
    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) "dectalk-gui-$arch-$([guid]::NewGuid().ToString('N'))"
    $argv = @()
    if ($dockerHost) { $argv += @("-H", "ssh://$dockerHost") }
    $argv += @("build", "--platform", "linux/$arch")
    # CI's sccache-action exports these; the Dockerfile then compiles through sccache
    if ($env:ACTIONS_RUNTIME_TOKEN -and $env:ACTIONS_RESULTS_URL) {
        $argv += @("--secret", "id=gha_token,env=ACTIONS_RUNTIME_TOKEN", "--secret", "id=gha_url,env=ACTIONS_RESULTS_URL")
    }
    $argv += Get-DockerVersionArgs
    $argv += @("-f", (Join-Path $gui "linux/Dockerfile"),
               "--output", "type=local,dest=$tmp", $root)
    & docker @argv
    if ($LASTEXITCODE -ne 0) { throw "docker build for linux/$arch failed" }
    Collect (Get-ChildItem $tmp -File)
    # with -NoDist the bundles stay where Collect lists them
    if (-not $NoDist) { Remove-Item $tmp -Recurse -Force }
}

$built = @()
foreach ($x in $targets) {
    if ($Only -and $x.n -ne $Only) { continue }
    $cur = $x.n
    Write-Host ""
    Write-Host "=== $($x.n) " -NoNewline
    Write-Host "($($x.note))" -ForegroundColor DarkGray

    switch ($x.n) {
        { $_ -in "windows-amd64", "windows-x86" } {
            if (-not $IsWindows) {
                if ($Only) { throw "$($x.n) builds only on Windows; CI's Windows runner builds it" }
                Write-Host "  skipped: builds only on Windows; CI's Windows runner builds it" -ForegroundColor Yellow
                continue
            }
            if ((& rustup target list --installed) -notcontains $x.t) {
                & rustup target add $x.t
                if ($LASTEXITCODE -ne 0) { throw "rustup target add $($x.t) failed" }
            }
            $release = Join-Path $gui "target/$($x.t)/release"
            $bundle = Join-Path $release "bundle"
            # stale installers of an older version must not be collected
            if (Test-Path $bundle) { Remove-Item $bundle -Recurse -Force }
            # The SAPI 5 voices: tauri.windows.conf.json ships this folder as
            # <install dir>\sapi\ and registers it. An x64 install serves
            # 32-bit programs too, through the x86 DLL and the x64 app.
            $sapiArch = if ($x.arch -eq "x64") { @("x64", "x86") } else { @("x86") }
            & (Join-Path $root "ttsbuild/ttsvoice/sapi/build.ps1") -Out (Join-Path $gui "target/ttsvoice-sapi") `
                -Helper "dectalk-gui.exe" -Arch $sapiArch -TargetDir (Join-Path $gui "target/ttsvoice-sapi-build")
            Push-Location $gui
            try {
                $versionArgs = Get-TauriVersionArgs
                & cargo tauri build --target $x.t --bundles nsis,msi @versionArgs
                if ($LASTEXITCODE -ne 0) { throw "$($x.n) failed" }
                # the renderer is the same executable started with --render
                $exe = Join-Path $release "dectalk-gui.exe"
                $wav = Join-Path ([System.IO.Path]::GetTempPath()) "dectalk-gui-check.raw"
                $p = Start-Process $exe -ArgumentList "--render", "11025" -NoNewWindow -Wait -PassThru `
                    -RedirectStandardInput (Join-Path $gui "tools/check.txt") -RedirectStandardOutput $wav
                $n = (Get-Item $wav).Length
                if ($p.ExitCode -ne 0 -or $n -lt 10000) { throw "$($x.n): the built app does not render ($n bytes)" }
                Write-Host "  the renderer made $n bytes" -ForegroundColor DarkGray
                # and so is a system voice's helper
                $p = Start-Process $exe -ArgumentList "--ttsvoice", "voices" -NoNewWindow -Wait -PassThru `
                    -RedirectStandardOutput $wav
                $doc = Get-Content $wav -Raw | ConvertFrom-Json
                Remove-Item $wav
                if ($p.ExitCode -ne 0 -or $doc.voices.Count -lt 1) { throw "$($x.n): --ttsvoice voices does not answer" }
                Write-Host "  --ttsvoice voices lists $($doc.voices.Count) voices" -ForegroundColor DarkGray
            } finally {
                Pop-Location
            }
            $conf = Get-Content (Join-Path $gui "tauri.conf.json") -Raw | ConvertFrom-Json
            $portable = Join-Path $bundle "$($conf.productName)_$($conf.version)_$($x.arch)-portable.exe"
            Copy-Item $exe $portable -Force
            Reset-BundleType $portable
            $files = @(Get-ChildItem (Join-Path $bundle "nsis") -Filter "*.exe") +
                     @(Get-ChildItem (Join-Path $bundle "msi") -Filter "*.msi") +
                     @(Get-Item $portable)
            Collect $files
        }
        "linux-amd64" {
            Build-Linux "amd64" ""
        }
        "linux-arm64" {
            if (-not $Arm64Host -and -not $onArm64) {
                Write-Host "  no -Arm64Host: building under qemu on this host's Docker, expect a long wait" -ForegroundColor Yellow
            }
            Build-Linux "arm64" $Arm64Host
        }
        "macos-universal" {
            & ssh -t $MacHost "security unlock-keychain ~/Library/Keychains/login.keychain-db && cd $MacGui && bash build_macos.sh"
            if ($LASTEXITCODE -ne 0) { throw "macos-universal failed" }
            # build_macos.sh writes it into gui/dist over NFS
            $dmg = Get-ChildItem $guiDist -Filter "DECTalk_*_universal.dmg" |
                Sort-Object LastWriteTime | Select-Object -Last 1
            if ($guiDist -ne $distFull -and -not $NoDist) {
                Copy-Item $dmg.FullName (Join-Path $distFull $dmg.Name) -Force
            }
            $built += [pscustomobject]@{
                Target = $cur; Name = $dmg.Name; MB = [math]::Round($dmg.Length / 1MB, 1)
            }
        }
    }
}

Write-Host ""
$built | Format-Table Target, Name, MB -AutoSize
if (-not $NoDist) { Write-Host "collected into $distFull" -ForegroundColor Green }
