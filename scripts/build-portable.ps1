param(
    [switch]$Release
)

$ErrorActionPreference = "Stop"

$ProjectRoot = Split-Path -Parent $PSScriptRoot
$TargetProfile = if ($Release) { "release" } else { "debug" }
$BuiltExe = Join-Path $ProjectRoot "src-tauri\target\$TargetProfile\recallplay.exe"
$DestExe = Join-Path $ProjectRoot "RecallPlay.exe"

# Find Visual Studio Build Tools vcvars64.bat via vswhere
$VsWhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$VcVars = $null
if (Test-Path $VsWhere) {
    $VsPath = & $VsWhere -latest -products * -property installationPath
    if ($VsPath) {
        $Candidate = Join-Path $VsPath "VC\Auxiliary\Build\vcvars64.bat"
        if (Test-Path $Candidate) {
            $VcVars = $Candidate
        }
    }
}

$BuildArgs = if ($Release) { "--no-bundle" } else { "--debug --no-bundle" }
Write-Host "Building RecallPlay ($TargetProfile)..." -ForegroundColor Cyan

if ($VcVars) {
    cmd /c "call `"$VcVars`" >nul && cd /d `"$ProjectRoot`" && npm run tauri -- build $BuildArgs"
} else {
    Push-Location $ProjectRoot
    cmd /c "npm run tauri -- build $BuildArgs"
    Pop-Location
}

if ($LASTEXITCODE -ne 0) {
    throw "Build failed with exit code $LASTEXITCODE."
}

if (-not (Test-Path $BuiltExe)) {
    throw "Expected build output not found: $BuiltExe"
}

Copy-Item -Path $BuiltExe -Destination $DestExe -Force

$SizeMB = [Math]::Round((Get-Item $DestExe).Length / 1MB, 2)
Write-Host "Done! Portable build copied to: $DestExe ($SizeMB MB)" -ForegroundColor Green
Write-Host "Portable data directory will be: $(Join-Path $ProjectRoot 'data')" -ForegroundColor DarkGray
