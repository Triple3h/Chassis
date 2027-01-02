# Windows PowerShell 5.1. Rust writes this script with a UTF-8 BOM.
param([ValidateSet('replace','restore')][string]$mode, [int]$targetPid,
      [string]$target, [string]$staged, [string]$backup, [string]$log)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $log
$pending = Join-Path $root 'pending.json'
$ready = Join-Path $root 'ready.json'
$failure = Join-Path $root 'failure.txt'
$parent = Split-Path -Parent $target
$exe = Join-Path $target 'Chassis.exe'
$parts = @('resources','icon.ico','Chassis.exe')
$undo = New-Object System.Collections.Stack
$ticket = [guid]::NewGuid().ToString('N')
$utf8 = New-Object System.Text.UTF8Encoding($false)

function Write-Log([string]$message) {
  $stamp = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
  Add-Content -LiteralPath $log -Value "$stamp [shell-swap] $message" -Encoding UTF8 -ErrorAction SilentlyContinue
}

function Write-Failure([string]$reason) {
  Write-Log $reason
  [IO.File]::Delete((Join-Path $root 'failure-notified.txt'))
  [IO.File]::WriteAllText($failure, "$reason 请关闭占用程序后重试，或使用官网 EXE 安装包。详情见 hot/shell/swap.log。", $utf8)
}

function Move-Unit([string]$from, [string]$to) {
  # Directory.Move/File.Move never nest a source under an existing destination.
  $dir = [IO.Directory]::Exists($from)
  for ($i = 0; ; $i++) {
    try {
      if ($dir) { [IO.Directory]::Move($from, $to) }
      else { [IO.File]::Move($from, $to) }
      return
    } catch {
      if ($i -ge 8) { throw "无法移动 $from，请检查文件是否被占用或目录是否可写。$($_.Exception.Message)" }
      Start-Sleep -Milliseconds 250
    }
  }
}

function Move-Tracked([string]$from, [string]$to) {
  Move-Unit $from $to
  $undo.Push(@{From=$to; To=$from})
}

function Undo-Changes {
  while ($undo.Count) {
    $step = $undo.Peek()
    Move-Unit $step.From $step.To
    [void]$undo.Pop()
  }
  Write-Log '已撤销本次替换，原安装保持不变'
}

function Swap-Package([string]$incoming, [string]$outgoing) {
  if (Test-Path -LiteralPath $outgoing) { throw "备份位置已存在：$outgoing" }
  try {
    Move-Tracked $target $outgoing
  } catch {
    if (!(Test-Path -LiteralPath $target) -or (Test-Path -LiteralPath $outgoing)) { throw }
    Write-Log "安装目录被占用，改用组件替换：$target"
    [void][IO.Directory]::CreateDirectory($outgoing)
    foreach ($name in $parts) {
      $installed = Join-Path $target $name
      $next = Join-Path $incoming $name
      if (Test-Path -LiteralPath $installed) { Move-Tracked $installed (Join-Path $outgoing $name) }
      if (Test-Path -LiteralPath $next) { Move-Tracked $next $installed }
    }
    return
  }
  Move-Tracked $incoming $target
  # Keep user data and the original NSIS uninstaller even for a portable ZIP update.
  foreach ($file in Get-ChildItem -LiteralPath $outgoing -Force) {
    if ($file.Name -notin $parts) { Move-Tracked $file.FullName (Join-Path $target $file.Name) }
  }
}

function Assert-Package([string]$dir, [string]$expected) {
  foreach ($name in @('Chassis.exe','resources\kernel\launcher-kernel.exe','resources\ui\index.html')) {
    if (![IO.File]::Exists((Join-Path $dir $name))) { throw "缺少 $name" }
  }
  $start = New-Object Diagnostics.ProcessStartInfo
  $plugins = Join-Path $dir 'resources\builtin-plugins'
  $dirs = @(Get-ChildItem -LiteralPath $plugins -Directory)
  if (!$dirs.Count) { throw '插件目录为空' }
  foreach ($plugin in $dirs) {
    $spec = [IO.File]::ReadAllText((Join-Path $plugin.FullName 'package.json')) | ConvertFrom-Json
    if (!$spec.commands) { throw "插件命令清单为空：$($plugin.Name)" }
    foreach ($command in $spec.commands) {
      $file = if ($command.mode -eq 'view') { 'index.html' } else { "$($command.name).exe" }
      if ((Get-Item -LiteralPath (Join-Path $plugin.FullName $file)).Length -le 0) { throw "插件入口损坏：$file" }
    }
  }
  $start.FileName = Join-Path $dir 'Chassis.exe'
  $start.Arguments = '--hot-probe'
  $start.WorkingDirectory = $parent
  $start.UseShellExecute = $false
  $start.CreateNoWindow = $true
  $start.RedirectStandardOutput = $true
  $start.StandardOutputEncoding = $utf8
  $probe = [Diagnostics.Process]::Start($start)
  try {
    if (!$probe.WaitForExit(8000)) { $probe.Kill(); throw '版本自检超时' }
    $info = $probe.StandardOutput.ReadToEnd() | ConvertFrom-Json
    if ($probe.ExitCode -ne 0 -or $info.version -ne $expected -or $info.bundle -ne $dir -or $info.platform -ne 'windows') {
      throw "安装版本校验失败，预期 $expected，实际 $($info.version)"
    }
  } finally { $probe.Dispose() }
}

function Start-Checked([string]$expected, [bool]$requireReceipt) {
  Assert-Package $target $expected
  $shellLog = Join-Path (Split-Path -Parent (Split-Path -Parent $root)) 'logs\shell.log'
  $offset = if ([IO.File]::Exists($shellLog)) { (Get-Item -LiteralPath $shellLog).Length } else { 0 }
  $script:child = Start-Process -FilePath $exe -WorkingDirectory $parent -PassThru
  $deadline = [DateTime]::UtcNow.AddSeconds(35)
  while ([DateTime]::UtcNow -lt $deadline) {
    if ($child.HasExited) { throw "启动进程 $($child.Id) 提前退出" }
    if ($requireReceipt) {
      if ([IO.File]::Exists($ready) -and ![IO.File]::Exists($pending)) {
        $ack = [IO.File]::ReadAllText($ready) | ConvertFrom-Json
        if ($ack.pid -ne $child.Id -or $ack.target -ne $target -or $ack.version -ne $expected -or $ack.requestedAt -ne $ledger.requestedAt) {
          throw '运行版本或启动回执不匹配'
        }
        return
      }
    } elseif ([IO.File]::Exists($shellLog)) {
      # An older shell being restored may not support ready.json.
      $stream = [IO.File]::Open($shellLog,'Open','Read','ReadWrite')
      try {
        $stream.Position = $offset
        $reader = New-Object IO.StreamReader($stream,$utf8)
        if ($reader.ReadToEnd().Contains('内核就绪：UI 端口')) { return }
      } finally { $stream.Dispose() }
    }
    Start-Sleep -Milliseconds 200
  }
  throw "v$expected 启动后未收到内核就绪回执"
}

$ledger = [IO.File]::ReadAllText($pending) | ConvertFrom-Json
if ($ledger.target -ne $target -or $ledger.backup -ne $backup -or $backup -ne "$target.chassis-backup") {
  throw '更新台账与目标不符'
}
$old = Get-Process -Id $targetPid -ErrorAction SilentlyContinue
if ($old -and !$old.WaitForExit(60000)) {
  Write-Failure '旧进程退出超时，未替换。'
  [IO.File]::Delete($pending)
  exit 1
}
$child = $null
try {
  if ($mode -eq 'restore') {
    Write-Log "启动保护回滚至 $($ledger.fromVersion)"
    Assert-Package $backup $ledger.fromVersion
    Swap-Package $backup "$target.failed-$ticket"
    [IO.File]::Delete($pending)
    Write-Failure "新版连续启动失败，已换回 v$($ledger.fromVersion)。"
    Start-Checked $ledger.fromVersion $false
    if ([IO.Directory]::Exists($backup)) {
      try { [IO.Directory]::Delete($backup, $false) } catch { Write-Log "保留备份目录：$backup" }
    }
  } else {
    Write-Log "开始替换：$target → v$($ledger.toVersion)"
    $incoming = "$target.incoming-$ticket"
    [void][IO.Directory]::CreateDirectory($incoming)
    foreach ($name in $parts) {
      $item = Join-Path $staged $name
      if (Test-Path -LiteralPath $item) { Copy-Item -LiteralPath $item -Destination $incoming -Recurse -Force }
    }
    Assert-Package $incoming $ledger.toVersion
    if (Test-Path -LiteralPath $backup) { Move-Unit $backup "$backup.previous-$ticket" }
    [IO.File]::Delete($ready)
    [IO.File]::Delete($failure)
    Swap-Package $incoming $backup
    Start-Checked $ledger.toVersion $true
    if ([IO.Directory]::Exists($incoming)) {
      try { [IO.Directory]::Delete($incoming, $false) } catch { Write-Log "保留暂存目录：$incoming" }
    }
  }
  Write-Log "新实例已就绪：$target"
} catch {
  $reason = $_.Exception.Message
  Write-Log "更新失败：$reason"
  try {
    if ($script:child -and !$script:child.HasExited) {
      $script:child.Kill()
      if (!$script:child.WaitForExit(10000)) { throw '候选进程仍在运行，保留备份' }
    }
    Undo-Changes
    [IO.File]::Delete($pending)
    Write-Failure "更新失败，已撤销：$reason。"
    if ($mode -eq 'replace') {
      Start-Checked $ledger.fromVersion $false
      Write-Log "已恢复 v$($ledger.fromVersion)"
    }
  } catch {
    Write-Failure "自动恢复失败，请保留备份 $backup 并手动修复。原因：$($_.Exception.Message)。"
  }
  exit 1
}
