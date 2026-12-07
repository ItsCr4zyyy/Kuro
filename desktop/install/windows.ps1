# Kuro pro Windows: instalace, aktualizace a odinstalace (bez práv správce).
#
#   irm https://raw.githubusercontent.com/ItsCr4zyyy/Kuro/main/desktop/install/windows.ps1 | iex
#   odinstalace:  $env:KURO_UNINSTALL=1; irm …/windows.ps1 | iex
#
# Program jde do %LOCALAPPDATA%\Programs\Kuro, zástupce do nabídky Start.
# Knihovna mpv je přímo v balíčku, nic dalšího se neinstaluje.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'   # jinak je Invoke-WebRequest velmi pomalý

$repo = 'ItsCr4zyyy/Kuro'
$asset = 'kuro-windows-x64.zip'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Kuro'
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'Kuro.lnk'
$userData = Join-Path $env:APPDATA 'Kuro'

function Say($t) { Write-Host "> $t" -ForegroundColor Red }

Get-Process kuro -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$dir*" } | ForEach-Object {
    Say 'Kuro běží, zavírám ho…'
    $_ | Stop-Process -Force
    Start-Sleep -Milliseconds 500
}

if ($env:KURO_UNINSTALL) {
    Say 'Odinstalovávám Kuro…'
    $unins = Join-Path $dir 'unins000.exe'
    if (Test-Path $unins) {
        # nainstalováno instalátorem: jeho odinstalátor (smaže i zástupce a položku v Aplikacích)
        $p = Start-Process $unins -ArgumentList '/SILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -PassThru
        $p.WaitForExit()
        for ($i = 0; $i -lt 30 -and (Test-Path (Join-Path $dir 'kuro.exe')); $i++) { Start-Sleep 1 }
    }
    Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item $menu -Force -ErrorAction SilentlyContinue
    $env:KURO_UNINSTALL = $null
    if (Test-Path $userData) {
        $a = Read-Host "Smazat i tvoje data (historie, oblíbené, nastavení v $userData)? [a/N]"
        if ($a -match '^[aAyY]') {
            Remove-Item $userData -Recurse -Force
            Remove-Item (Join-Path $env:LOCALAPPDATA 'Kuro') -Recurse -Force -ErrorAction SilentlyContinue
            Say 'Data smazána.'
        }
    }
    Say 'Hotovo.'
    return
}

Say 'Hledám poslední verzi Kuro pro počítač…'
# Jen vydání pro počítač (tag desktop-v…); vydání pro Android se přeskočí.
$releases = Invoke-RestMethod "https://api.github.com/repos/$repo/releases?per_page=30" -Headers @{ 'User-Agent' = 'Kuro-installer' }
$rel = $releases | Where-Object { -not $_.draft -and $_.tag_name -like 'desktop-v*' } | Select-Object -First 1
$url = $rel.assets | Where-Object { $_.name -eq $asset } | Select-Object -First 1 -ExpandProperty browser_download_url
if (-not $url) { throw 'Na GitHubu zatím není vydání pro počítač.' }

# Instalátor (od 0.1.3): zástupce na ploše, položka v Aplikacích, odinstalátor.
$setup = $rel.assets | Where-Object { $_.name -eq 'kuro-windows-setup.exe' } | Select-Object -First 1 -ExpandProperty browser_download_url
if ($setup) {
    $exe = Join-Path ([IO.Path]::GetTempPath()) ("kuro-setup-" + [guid]::NewGuid() + ".exe")
    try {
        Say "Stahuji $($rel.tag_name)…"
        Invoke-WebRequest $setup -OutFile $exe -UseBasicParsing
        Say 'Instaluji…'
        $p = Start-Process $exe -ArgumentList '/SILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CLOSEAPPLICATIONS' -PassThru
        $null = $p.Handle
        $p.WaitForExit()
        if ($p.ExitCode) { throw "Instalace se nepovedla (kód $($p.ExitCode))." }
    } finally {
        Remove-Item $exe -Force -ErrorAction SilentlyContinue
    }
    Say 'Hotovo. Kuro najdeš na ploše a v nabídce Start.'
    Say 'Aktualizace: v Kuro > Nastavení > Aktualizace (nebo spusť tenhle příkaz znovu).'
    Say 'Odinstalace: Nastavení Windows > Aplikace > Kuro.'
    return
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("kuro-" + [guid]::NewGuid())
New-Item -ItemType Directory $tmp | Out-Null
try {
    Say "Stahuji $($rel.tag_name)…"
    Invoke-WebRequest $url -OutFile "$tmp\$asset" -UseBasicParsing
    Expand-Archive "$tmp\$asset" "$tmp\x"
    if (-not (Test-Path "$tmp\x\Kuro\kuro.exe")) { throw 'Balíček je poškozený.' }

    Say "Instaluji do $dir…"
    Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory $dir -Force | Out-Null
    Copy-Item "$tmp\x\Kuro\*" $dir -Recurse -Force

    $sh = (New-Object -ComObject WScript.Shell).CreateShortcut($menu)
    $sh.TargetPath = Join-Path $dir 'kuro.exe'
    $sh.WorkingDirectory = $dir
    $sh.Description = 'Kuro: filmy, seriály a anime'
    $sh.Save()
} finally {
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
Say 'Hotovo. Kuro najdeš v nabídce Start.'
Say 'Aktualizace: v Kuro > Nastavení > Aktualizace (nebo spusť tenhle příkaz znovu).'
