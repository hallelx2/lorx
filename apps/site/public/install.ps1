# Installs bit, the Lorx command line, on Windows.
#
#   irm https://bit.lorx.space/install.ps1 | iex
#
# Settings (environment variables):
#   BIT_VERSION       a version to install, such as 0.1.0 (default: the latest)
#   BIT_INSTALL_DIR   where to put bit.exe (default: %LOCALAPPDATA%\Programs\bit)
#   BIT_DOWNLOAD_URL  where releases live (default: https://git.lorx.space/dl/bit)
#
# It downloads the archive for this machine, checks it against the release's SHA256SUMS, puts
# bit.exe in BIT_INSTALL_DIR and adds that directory to your user PATH. No administrator rights.

& {
  $ErrorActionPreference = 'Stop'
  Set-StrictMode -Version Latest
  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

  function Fail($message) {
    Write-Host "bit install: $message" -ForegroundColor Red
    throw "bit install: $message"
  }

  $base = if ($env:BIT_DOWNLOAD_URL) { $env:BIT_DOWNLOAD_URL.TrimEnd('/') } else { 'https://git.lorx.space/dl/bit' }
  $dir = if ($env:BIT_INSTALL_DIR) { $env:BIT_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\bit' }

  # The machine's own architecture, not the (possibly emulated) PowerShell process's.
  $arch = $env:PROCESSOR_ARCHITEW6432
  if (-not $arch) { $arch = $env:PROCESSOR_ARCHITECTURE }
  $target = switch ($arch) {
    'AMD64' { 'x86_64-pc-windows-msvc' }
    'ARM64' { 'aarch64-pc-windows-msvc' }
    default { Fail "no bit build for $arch yet: build it from source with cargo install --locked --path crates/bit in a checkout of Lorx" }
  }

  $version = $env:BIT_VERSION
  if (-not $version) {
    try { $version = (Invoke-RestMethod -UseBasicParsing "$base/latest") } catch { Fail "could not find the latest version at $base/latest" }
  }
  $version = "$version".Trim().TrimStart('v')
  if ($version -notmatch '^[0-9A-Za-z.+-]+$') { Fail "`"$version`" is not a version" }

  $archive = "bit-$version-$target.zip"
  $tmp = Join-Path ([IO.Path]::GetTempPath()) ("bit-install-" + [Guid]::NewGuid())
  New-Item -ItemType Directory -Path $tmp | Out-Null
  try {
    Write-Host "Downloading bit $version for $target"
    try {
      Invoke-WebRequest -UseBasicParsing "$base/v$version/$archive" -OutFile (Join-Path $tmp $archive)
      Invoke-WebRequest -UseBasicParsing "$base/v$version/SHA256SUMS" -OutFile (Join-Path $tmp 'SHA256SUMS')
    } catch { Fail "could not download bit $version from $base ($($_.Exception.Message))" }

    $line = Get-Content (Join-Path $tmp 'SHA256SUMS') | Where-Object { $_ -match "^[0-9a-fA-F]{64} [ *]$([regex]::Escape($archive))$" } | Select-Object -First 1
    if (-not $line) { Fail "SHA256SUMS does not list $archive" }
    $want = $line.Substring(0, 64).ToLowerInvariant()
    $got = (Get-FileHash -Algorithm SHA256 (Join-Path $tmp $archive)).Hash.ToLowerInvariant()
    if ($want -ne $got) { Fail "$archive does not match its checksum: not installing it" }

    Expand-Archive -Path (Join-Path $tmp $archive) -DestinationPath $tmp -Force
    $exe = Join-Path $tmp 'bit.exe'
    if (-not (Test-Path $exe)) { Fail "$archive has no bit.exe in it" }

    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $dest = Join-Path $dir 'bit.exe'
    # A running bit.exe cannot be overwritten, but it can be renamed out of the way.
    $old = "$dest.old"
    $hadOld = Test-Path $dest
    if ($hadOld) {
      Remove-Item -Force $old -ErrorAction SilentlyContinue
      try { Move-Item -Force $dest $old } catch { Fail "could not replace $dest (is bit running?)" }
    }
    try {
      Copy-Item $exe $dest
    } catch {
      # Never leave the machine with no bit: the one that was there goes back.
      if ($hadOld) { Move-Item -Force $old $dest -ErrorAction SilentlyContinue }
      Fail "could not write $dest ($($_.Exception.Message))"
    }
    Remove-Item -Force $old -ErrorAction SilentlyContinue
  } finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
  }

  # The user PATH is read and written as stored, unexpanded, so entries such as
  # %USERPROFILE%\bin stay variables instead of becoming today's fixed paths.
  # A profile without the key yet gets it made, rather than silently no PATH entry.
  if (-not (Test-Path 'HKCU:\Environment') -and $env:OS -eq 'Windows_NT') { New-Item -Path 'HKCU:\Environment' -Force | Out-Null }
  if (Test-Path 'HKCU:\Environment') {
    $key = Get-Item 'HKCU:\Environment'
    $raw = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    $parts = @($raw -split ';' | Where-Object { $_ })
    $expanded = @($parts | ForEach-Object { [Environment]::ExpandEnvironmentVariables($_).TrimEnd('\') })
    if ($expanded -notcontains $dir.TrimEnd('\')) {
      Set-ItemProperty -Path 'HKCU:\Environment' -Name 'Path' -Value (($parts + $dir) -join ';') -Type ExpandString
      # Tell running programs (Explorer, new terminals) the environment changed: setting any user
      # variable through .NET broadcasts WM_SETTINGCHANGE.
      [Environment]::SetEnvironmentVariable('BIT_INSTALL_TOUCH', '1', 'User')
      [Environment]::SetEnvironmentVariable('BIT_INSTALL_TOUCH', $null, 'User')
      Write-Host "Added $dir to your user PATH (new terminals will see it)."
    }
  }
  if (($env:Path -split ';') -notcontains $dir) { $env:Path = "$env:Path;$dir" }

  # Only for the message: the install is done whether or not this runs (antivirus may hold it).
  $installed = try { & $dest --version 2>$null } catch { $null }
  Write-Host "Installed $(if ($installed) { $installed } else { "bit $version" }) to $dest"
  Write-Host ''
  # bit runs on top of git: say so now, rather than on the first command.
  if (Get-Command git -ErrorAction SilentlyContinue) {
    Write-Host 'Next: bit setup   (checks git, your commit name and email, and signs you in)'
  } else {
    Write-Host ''
    Write-Host "bit needs git, and git isn't installed. Install it:"
    Write-Host '  winget install --id Git.Git -e'
    Write-Host 'Then open a new terminal and run: bit setup'
  }
}
