param(
  [string]$Root = (Join-Path $(if ($env:CLAUDE_TMP_ROOT) { $env:CLAUDE_TMP_ROOT } else { 'D:\d' }) 'wdiag\e2e'),
  [int]$IdleSec = 0,
  [switch]$SkipBuild,
  [string[]]$Only = @(),
  [switch]$InDesktop,
  [string]$OutFile = ''
)
$ErrorActionPreference = 'Stop'
$Only = @($Only | ForEach-Object { $_ -split ',' } | Where-Object { $_ })
$Prefix = 'wdiag-test-'
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Clsid = (Select-String -Path (Join-Path $RepoRoot 'hook\src\proto.rs') -Pattern 'CLSID_STR: &str = "(\{[^"]+\})"').Matches[0].Groups[1].Value
$Exe = Join-Path $RepoRoot 'target\release\wdiag.exe'
$Version = (Select-String -Path (Join-Path $RepoRoot 'app\Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$Stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$Tag = "wdiag-e2e-$Stamp"
$Work = Join-Path $Root "work-$Stamp"
$SrcDir = Join-Path $Work 'src'
$DstDir = Join-Path $Work 'dst'
$Started = New-Object System.Collections.Generic.List[int]

function Invoke-Build {
  Push-Location $RepoRoot
  try {
    & cmd.exe /c 'cargo build --release 2>&1' | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed: $LASTEXITCODE" }
  } finally { Pop-Location }
}

$AllTests = @('positive', 'crash-recovery', 'negative', 'retry-blocked-then-cancel', 'status-panel', 'single-file', 'path-unknown', 'context-menu', 'elevated-kill', 'elevated-scan', 'elevated-find', 'install', 'hook-exact-path', 'install-consent', 'offline', 'translation', 'tray', 'update', 'uninstall-dll-in-use')
$VersionMajor = [int]($Version.Split('.')[0])
# The variant must always be newer than the built version, and the guard version newer than the variant.
$VariantVersion = "$($VersionMajor + 1).0.0"
$NewerThanVariant = "$($VersionMajor + 2).0.0"
$VariantExe = Join-Path $Root "variant\wdiag-$VariantVersion.exe"

function Invoke-VariantBuild {
  New-Item -ItemType Directory -Force (Join-Path $Root 'variant') | Out-Null
  $env:WDIAG_VERSION_OVERRIDE = $VariantVersion
  Push-Location $RepoRoot
  try {
    & cmd.exe /c "cargo build --release --target-dir `"$Root\variant-target`" 2>&1" | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "variant build failed: $LASTEXITCODE" }
  } finally {
    Pop-Location
    Remove-Item Env:\WDIAG_VERSION_OVERRIDE -ErrorAction SilentlyContinue
  }
  Copy-Item (Join-Path $Root 'variant-target\release\wdiag.exe') $VariantExe -Force
}

if (-not $InDesktop) {
  if (-not $SkipBuild) { Invoke-Build }
  if (-not $SkipBuild -and ($Only.Count -eq 0 -or $Only -contains 'update')) { Invoke-VariantBuild }
  Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Desk {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct STARTUPINFO { public int cb; public string lpReserved, lpDesktop, lpTitle; public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute, dwFlags; public short wShowWindow, cbReserved2; public IntPtr lpReserved2, hStdInput, hStdOutput, hStdError; }
  [StructLayout(LayoutKind.Sequential)] struct PI { public IntPtr hProcess, hThread; public int pid, tid; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateDesktopW(string n, string d, IntPtr dm, int f, uint a, IntPtr sa);
  [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr h);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool CreateProcessW(string app, string cmd, IntPtr pa, IntPtr ta, bool inh, uint flags, IntPtr env, string cwd, ref STARTUPINFO si, out PI pi);
  [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr h, uint ms);
  [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr h, out uint code);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  public static int Run(string name, string cmd, string cwd) {
    IntPtr d = CreateDesktopW(name, null, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero);
    if (d == IntPtr.Zero) return -1;
    try {
      STARTUPINFO si = new STARTUPINFO();
      si.cb = Marshal.SizeOf(si);
      si.lpDesktop = "winsta0\\" + name;
      PI pi;
      if (!CreateProcessW(null, cmd, IntPtr.Zero, IntPtr.Zero, false, 0x08000000, IntPtr.Zero, cwd, ref si, out pi)) return -2;
      WaitForSingleObject(pi.hProcess, 0xFFFFFFFF);
      uint code;
      GetExitCodeProcess(pi.hProcess, out code);
      CloseHandle(pi.hProcess);
      CloseHandle(pi.hThread);
      return (int)code;
    } finally { CloseDesktop(d); }
  }
}
'@
  $out = Join-Path $Root "result-$Stamp.json"
  New-Item -ItemType Directory -Force $Root | Out-Null
  $cmd = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" -InDesktop -SkipBuild -OutFile `"$out`" -Root `"$Root`" -IdleSec $IdleSec -Only `"$($Only -join ',')`""
  $code = [Desk]::Run("wdiag-e2e-$Stamp", $cmd, $RepoRoot)
  if (Test-Path $out) { Get-Content -Raw $out; Remove-Item $out -Force }
  exit $code
}
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;
public static class W {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder sb, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder sb, int n);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
  [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr hMenu);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetMenuString(IntPtr h, uint pos, StringBuilder sb, int n, uint flags);
  [DllImport("user32.dll")] static extern uint GetMenuState(IntPtr h, uint pos, uint flags);
  [DllImport("user32.dll")] static extern int GetMenuItemID(IntPtr h, int pos);
  [DllImport("user32.dll")] public static extern IntPtr GetSubMenu(IntPtr h, int pos);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern uint RegisterWindowMessage(string s);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool GetUserPreferredUILanguages(uint flags, out uint n, StringBuilder buf, ref uint len);
  public static uint RegisterMessage(string s) { return RegisterWindowMessage(s); }
  public static string[] PreferredUi() {
    uint n = 0, len = 0;
    if (!GetUserPreferredUILanguages(0x8, out n, null, ref len) || len == 0) return new string[0];
    var sb = new StringBuilder((int)len);
    if (!GetUserPreferredUILanguages(0x8, out n, sb, ref len)) return new string[0];
    return sb.ToString().Split(new char[] { '\0' }, StringSplitOptions.RemoveEmptyEntries);
  }
  public static string[] MenuItems(IntPtr hmenu) {
    int n = GetMenuItemCount(hmenu);
    var list = new List<string>();
    for (int i = 0; i < n; i++) {
      var sb = new StringBuilder(256);
      GetMenuString(hmenu, (uint)i, sb, 256, 0x400);
      uint st = GetMenuState(hmenu, (uint)i, 0x400);
      list.Add(i + "|" + GetMenuItemID(hmenu, i) + "|" + st + "|" + sb);
    }
    return list.ToArray();
  }
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int attr, out RECT r, int size);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, StringBuilder l);
  public static string CtlText(IntPtr h) { var sb = new StringBuilder(512); SendMessage(h, 0x0D, (IntPtr)512, sb); return sb.ToString(); }
  [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int cmd);
  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint a, bool i, uint pid);
  [DllImport("kernel32.dll")] static extern IntPtr VirtualAllocEx(IntPtr p, IntPtr a, UIntPtr s, uint t, uint pr);
  [DllImport("kernel32.dll")] static extern bool VirtualFreeEx(IntPtr p, IntPtr a, UIntPtr s, uint t);
  [DllImport("kernel32.dll")] static extern bool WriteProcessMemory(IntPtr p, IntPtr a, byte[] b, int n, out IntPtr w);
  [DllImport("kernel32.dll")] static extern bool ReadProcessMemory(IntPtr p, IntPtr a, byte[] b, int n, out IntPtr r);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("user32.dll")] static extern bool OpenClipboard(IntPtr h);
  [DllImport("user32.dll")] static extern bool CloseClipboard();
  [DllImport("user32.dll")] static extern bool EmptyClipboard();
  [DllImport("user32.dll")] static extern int CountClipboardFormats();

  public static bool ClipHasAny() { return CountClipboardFormats() > 0; }
  public static void ClipClear() { if (OpenClipboard(IntPtr.Zero)) { EmptyClipboard(); CloseClipboard(); } }

  public static int[] Rect(IntPtr h) {
    RECT r;
    if (!GetWindowRect(h, out r)) return new int[4];
    return new int[] { r.Left, r.Top, r.Right, r.Bottom };
  }
  public static int[] VisualRect(IntPtr h) {
    RECT r;
    if (DwmGetWindowAttribute(h, 9, out r, 16) != 0) return new int[4];
    return new int[] { r.Left, r.Top, r.Right, r.Bottom };
  }

  public static object[][] Top() {
    var list = new List<object[]>();
    EnumWindows((h, l) => {
      var c = new StringBuilder(128); GetClassName(h, c, 128);
      var t = new StringBuilder(256); GetWindowText(h, t, 256);
      uint pid; GetWindowThreadProcessId(h, out pid);
      list.Add(new object[] { h.ToInt64(), (long)pid, IsWindowVisible(h), c.ToString(), t.ToString() });
      return true;
    }, IntPtr.Zero);
    return list.ToArray();
  }

  public static long[][] Find(string cls) {
    var list = new List<long[]>();
    foreach (var w in Top()) {
      if ((string)w[3] == cls) list.Add(new long[] { (long)w[0], (long)w[1], (bool)w[2] ? 1 : 0 });
    }
    return list.ToArray();
  }

  public static byte[] LvCall(IntPtr lv, uint pid, uint msg, IntPtr wp, Func<long, byte[]> build, int readAt, int readLen) {
    IntPtr ph = OpenProcess(0x38, false, pid);
    if (ph == IntPtr.Zero) return null;
    IntPtr mem = VirtualAllocEx(ph, IntPtr.Zero, (UIntPtr)4096u, 0x3000, 4);
    try {
      byte[] li = build(mem.ToInt64());
      IntPtr n;
      WriteProcessMemory(ph, mem, li, li.Length, out n);
      SendMessage(lv, msg, wp, mem);
      byte[] buf = new byte[readLen];
      if (readLen > 0) ReadProcessMemory(ph, (IntPtr)(mem.ToInt64() + readAt), buf, buf.Length, out n);
      return buf;
    } finally {
      VirtualFreeEx(ph, mem, UIntPtr.Zero, 0x8000);
      CloseHandle(ph);
    }
  }

  public static string ItemText(IntPtr lv, uint pid, int row, int sub) {
    byte[] b = LvCall(lv, pid, 0x1073, (IntPtr)row, mem => {
      byte[] li = new byte[88];
      BitConverter.GetBytes(1).CopyTo(li, 0);
      BitConverter.GetBytes(row).CopyTo(li, 4);
      BitConverter.GetBytes(sub).CopyTo(li, 8);
      BitConverter.GetBytes(mem + 256).CopyTo(li, 24);
      BitConverter.GetBytes(1000).CopyTo(li, 32);
      return li;
    }, 256, 2000);
    if (b == null) return null;
    string s = Encoding.Unicode.GetString(b);
    int z = s.IndexOf('\0');
    return z >= 0 ? s.Substring(0, z) : s;
  }

  public static void SetState(IntPtr lv, uint pid, int row, uint state, uint mask) {
    LvCall(lv, pid, 0x102B, (IntPtr)row, mem => {
      byte[] li = new byte[88];
      BitConverter.GetBytes(row).CopyTo(li, 4);
      BitConverter.GetBytes(state).CopyTo(li, 12);
      BitConverter.GetBytes(mask).CopyTo(li, 16);
      return li;
    }, 0, 0);
  }

  public static int RowCount(IntPtr lv) { return (int)SendMessage(lv, 0x1004, IntPtr.Zero, IntPtr.Zero); }
  public static bool RowChecked(IntPtr lv, int row) { return (((long)SendMessage(lv, 0x102C, (IntPtr)row, (IntPtr)0xF000)) >> 12) == 2; }
}

public class Recv : NativeWindow {
  public List<byte[]> Got = new List<byte[]>();
  public List<long> Tags = new List<long>();
  [StructLayout(LayoutKind.Sequential)] struct CDS { public IntPtr dwData; public int cbData; public IntPtr lpData; }
  public Recv() { var cp = new CreateParams(); cp.Caption = "wdiag-e2e-recv"; CreateHandle(cp); }
  protected override void WndProc(ref Message m) {
    if (m.Msg == 0x4A) {
      CDS c = (CDS)Marshal.PtrToStructure(m.LParam, typeof(CDS));
      byte[] b = new byte[c.cbData];
      Marshal.Copy(c.lpData, b, 0, c.cbData);
      Got.Add(b);
      Tags.Add(c.dwData.ToInt64());
      m.Result = (IntPtr)1;
      return;
    }
    base.WndProc(ref m);
  }

}
public class FakeTray {
  public List<int> Msgs = new List<int>();
  public List<int> Sigs = new List<int>();
  delegate IntPtr WndProcDelegate(IntPtr h, uint m, IntPtr w, IntPtr l);
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct WNDCLASSEX { public int cbSize; public int style; public WndProcDelegate proc; public int cbClsExtra, cbWndExtra; public IntPtr hInstance, hIcon, hCursor, hbrBackground; public string menu, cls; public IntPtr hIconSm; }
  [StructLayout(LayoutKind.Sequential)] struct MSG { public IntPtr hwnd; public uint message; public IntPtr wParam, lParam; public uint time; public int x, y; }
  [StructLayout(LayoutKind.Sequential)] struct CDS { public IntPtr dwData; public int cbData; public IntPtr lpData; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern short RegisterClassEx(ref WNDCLASSEX c);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateWindowEx(int ex, string cls, string name, int style, int x, int y, int w, int h, IntPtr parent, IntPtr menu, IntPtr inst, IntPtr p);
  [DllImport("user32.dll")] static extern IntPtr DefWindowProc(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern int GetMessage(out MSG m, IntPtr h, uint a, uint b);
  [DllImport("user32.dll")] static extern bool TranslateMessage(ref MSG m);
  [DllImport("user32.dll")] static extern IntPtr DispatchMessage(ref MSG m);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr h);
  [DllImport("user32.dll")] static extern void PostQuitMessage(int c);
  [DllImport("kernel32.dll")] static extern IntPtr GetModuleHandle(string n);
  WndProcDelegate keep;
  IntPtr hwnd;
  ManualResetEvent ready = new ManualResetEvent(false);
  public FakeTray() {
    keep = Proc;
    var t = new Thread(Run);
    t.IsBackground = true;
    t.Start();
    ready.WaitOne(5000);
  }
  void Run() {
    var c = new WNDCLASSEX();
    c.cbSize = Marshal.SizeOf(c);
    c.proc = keep;
    c.hInstance = GetModuleHandle(null);
    c.cls = "Shell_TrayWnd";
    RegisterClassEx(ref c);
    hwnd = CreateWindowEx(0, "Shell_TrayWnd", "", unchecked((int)0x80000000), 0, 0, 0, 0, IntPtr.Zero, IntPtr.Zero, c.hInstance, IntPtr.Zero);
    ready.Set();
    MSG m;
    while (GetMessage(out m, IntPtr.Zero, 0, 0) > 0) { TranslateMessage(ref m); DispatchMessage(ref m); }
  }
  IntPtr Proc(IntPtr h, uint m, IntPtr w, IntPtr l) {
    if (m == 0x4A) {
      CDS c = (CDS)Marshal.PtrToStructure(l, typeof(CDS));
      if (c.dwData.ToInt64() == 1 && c.cbData >= 8) {
        lock (Msgs) { Sigs.Add(Marshal.ReadInt32(c.lpData)); Msgs.Add(Marshal.ReadInt32(c.lpData, 4)); }
        return (IntPtr)1;
      }
      return IntPtr.Zero;
    }
    if (m == 0x10) { DestroyWindow(h); return IntPtr.Zero; }
    if (m == 0x2) { PostQuitMessage(0); return IntPtr.Zero; }
    return DefWindowProc(h, m, w, l);
  }
  public int[] Snapshot() { lock (Msgs) { return Msgs.ToArray(); } }
  public int[] SigSnapshot() { lock (Msgs) { return Sigs.ToArray(); } }
  public void Reset() { lock (Msgs) { Msgs.Clear(); Sigs.Clear(); } }
  public void Stop() { if (hwnd != IntPtr.Zero) PostMessage(hwnd, 0x10, IntPtr.Zero, IntPtr.Zero); }
}
'@ -ReferencedAssemblies System.Windows.Forms
[W]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null

$AE = [System.Windows.Automation.AutomationElement]
$Scope = [System.Windows.Automation.TreeScope]

function Find-Child($el, $prop, $value) {
  $el.FindFirst($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($prop, $value)))
}

function Start-Tagged([string]$body, [string]$workDir, [switch]$Sta) {
  $tag = "$Tag-$($Started.Count)"
  $psArgs = @('-NoProfile')
  if ($Sta) { $psArgs += '-STA' }
  $psArgs += @('-Command', "`$wdiagTag='$tag'; $body")
  $sp = @{ ArgumentList = $psArgs; WindowStyle = 'Hidden'; PassThru = $true }
  if ($workDir) { $sp.WorkingDirectory = $workDir }
  $p = Start-Process powershell.exe @sp
  $Started.Add($p.Id)
  $p
}

function Stop-Tagged([int]$id) {
  $p = Get-CimInstance Win32_Process -Filter "ProcessId=$id" -ErrorAction SilentlyContinue
  if ($p -and $p.Name -eq 'powershell.exe' -and $p.CommandLine -like "*$Tag*") { Stop-Process -Id $id -Force -ErrorAction SilentlyContinue }
}

function Stop-OurUi {
  Get-CimInstance Win32_Process -Filter "Name='wdiag.exe'" | Where-Object {
    $_.CommandLine -like '* --ui *' -and ($_.CommandLine -like "*e2e-$Stamp*")
  } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
}

function Stop-InstalledUnder([string]$dir) {
  Get-CimInstance Win32_Process -Filter "Name='wdiag.exe'" | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($dir, [StringComparison]::OrdinalIgnoreCase) } |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
}

function Wait-Until([scriptblock]$cond, [double]$timeoutSec, [int]$stepMs = 100) {
  $end = (Get-Date).AddSeconds($timeoutSec)
  do {
    $r = & $cond
    if ($r) { return $r }
    Start-Sleep -Milliseconds $stepMs
  } while ((Get-Date) -lt $end)
  $null
}

function Wait-Gone([int]$id, [double]$timeoutSec) {
  [bool](Wait-Until { -not (Get-Process -Id $id -ErrorAction SilentlyContinue) } $timeoutSec)
}

function Get-Owned([string]$cls, [int]$id) {
  [W]::Find($cls) | Where-Object { $_[1] -eq $id } | Select-Object -First 1
}

function Get-OrigWins($fx) {
  @([W]::Find('OperationStatusWindow') | Where-Object { $_[1] -eq $fx.trigger.Id })
}

function Get-OrigVisible($fx) {
  @(Get-OrigWins $fx | Where-Object { $_[2] -eq 1 }).Count
}

function Invoke-Exe([string]$exe, [string[]]$argList, [int]$timeoutSec = 30) {
  $quoted = @($argList | ForEach-Object { if ($_ -match '\s') { '"' + $_ + '"' } else { $_ } })
  $p = Start-Process $exe -ArgumentList $quoted -PassThru -WindowStyle Hidden
  $null = $p.Handle
  if (-not $p.WaitForExit($timeoutSec * 1000)) { return $null }
  $p.ExitCode
}

function Invoke-DialogFlow([string]$exe, [string[]]$argList, [int[]]$answers, [int]$timeoutSec = 40) {
  $quoted = @($argList | ForEach-Object { if ($_ -match '\s') { '"' + $_ + '"' } else { $_ } })
  $p = Start-Process $exe -ArgumentList $quoted -PassThru
  $null = $p.Handle
  $shown = 0
  foreach ($a in $answers) {
    $dlg = Wait-Until { Get-Owned '#32770' $p.Id } 10
    if (-not $dlg) { break }
    $shown++
    Start-Sleep -Milliseconds 300
    [W]::PostMessage([IntPtr]$dlg[0], 0x111, [IntPtr]$a, [IntPtr]::Zero) | Out-Null
    Wait-Until { -not [W]::IsWindow([IntPtr]$dlg[0]) } 5 | Out-Null
  }
  $exit = if ($p.WaitForExit($timeoutSec * 1000)) { $p.ExitCode } else { $null }
  @{ shown = $shown; exit = $exit }
}

function Get-InstalledWatchers([string]$dir) {
  $exe = Join-Path $dir 'wdiag.exe'
  @(Get-CimInstance Win32_Process -Filter "Name='wdiag.exe'" | Where-Object { $_.ExecutablePath -and ($_.ExecutablePath -ieq $exe) -and ($_.CommandLine -notlike '* --ui *') })
}

function New-Fixture([string]$name, [switch]$MinuteEdge, [string]$Parent = '', [datetime]$Created = [datetime]::MinValue) {
  $dir = if ($Parent) { Join-Path (Join-Path $SrcDir $Parent) $name } else { Join-Path $SrcDir $name }
  New-Item -ItemType Directory -Force $dir | Out-Null
  Set-Content -Path (Join-Path $dir 'package.json') -Value '{"name":"wdiag-test"}'
  if ($Created -ne [datetime]::MinValue) {
    (Get-Item $dir).CreationTime = $Created
  } elseif ($MinuteEdge) {
    $now = Get-Date
    (Get-Item $dir).CreationTime = $now.Date.AddHours($now.Hour).AddMinutes($now.Minute - 1).AddSeconds(59.5)
  }
  $ct = (Get-Item $dir).CreationTime
  @{ name = $name; dir = $dir; created = $ct.ToString('dd/MM/yyyy HH:mm'); created2 = $ct.AddSeconds(2).ToString('dd/MM/yyyy HH:mm') }
}

function Start-Scenario([string]$name, [switch]$MinuteEdge, [string]$Parent = '', [datetime]$Created = [datetime]::MinValue) {
  $fx = New-Fixture $name -MinuteEdge:$MinuteEdge -Parent $Parent -Created $Created
  $fx.lock = Start-Tagged 'Start-Sleep 600' $fx.dir
  Start-Sleep -Milliseconds 800
  $body = "`$s = New-Object -ComObject Shell.Application; `$s.NameSpace('$DstDir').MoveHere('$($fx.dir)', 0); Start-Sleep 600"
  $fx.t0 = Get-Date
  $fx.trigger = Start-Tagged $body $null -Sta
  $Scenarios.Add($fx)
  $fx
}

function Get-OrigTile($fx, [switch]$ForceShow) {
  foreach ($w in [W]::Find('OperationStatusWindow')) {
    if ($w[1] -ne $fx.trigger.Id) { continue }
    if ($ForceShow -and $w[2] -eq 0) { [W]::ShowWindowAsync([IntPtr]$w[0], 8) | Out-Null; Start-Sleep -Milliseconds 400 }
    try {
      $root = $AE::FromHandle([IntPtr]$w[0])
      $tiles = $root.FindAll($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::ClassNameProperty, 'OperationTileDialog')))
      foreach ($t in $tiles) {
        $item = Find-Child $t $AE::AutomationIdProperty 'eltItemName'
        $props = Find-Child $t $AE::AutomationIdProperty 'eltItemProps'
        if (-not $item -or -not $props) { continue }
        $date = (($props.Current.Name -replace '[^0-9/: ]', '') -replace '^[^0-9]*', '').Trim()
        if ($item.Current.Name -eq $fx.name -and ($date -eq $fx.created -or $date -eq $fx.created2)) {
          return @{ hwnd = [IntPtr]$w[0]; visible = ([W]::IsWindowVisible([IntPtr]$w[0])); tile = $t }
        }
      }
    } catch { }
  }
  $null
}

function Invoke-OrigCancel($fx) {
  $o = Get-OrigTile $fx -ForceShow
  if (-not $o) { return $false }
  $b = Find-Child $o.tile $AE::AutomationIdProperty 'eltInterruptCancelBtn'
  if (-not $b) { return $false }
  $b.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  $true
}

function Get-UiProcess($fx) {
  Get-CimInstance Win32_Process -Filter "Name='wdiag.exe'" | Where-Object { $_.CommandLine -like '* --ui *' -and $_.CommandLine -like "*--name $($fx.name) *" }
}

function Get-OurWindow($fx) {
  $ui = @(Get-UiProcess $fx)
  if ($ui.Count -ne 1) { return $null }
  foreach ($w in [W]::Find('WdiagDialog')) {
    if ($w[1] -eq $ui[0].ProcessId) { return @{ hwnd = [IntPtr]$w[0]; pid = [int]$ui[0].ProcessId; visible = ($w[2] -eq 1) } }
  }
  $null
}

function Get-Rows($ours) {
  $lv = [W]::GetDlgItem($ours.hwnd, 104)
  if ($lv -eq [IntPtr]::Zero) { return @() }
  $n = [W]::RowCount($lv)
  $rows = @()
  for ($i = 0; $i -lt $n; $i++) {
    $rows += [pscustomobject]@{
      index = $i
      process = [W]::ItemText($lv, [uint32]$ours.pid, $i, 0)
      command = [W]::ItemText($lv, [uint32]$ours.pid, $i, 1)
      parent = [W]::ItemText($lv, [uint32]$ours.pid, $i, 2)
      reason = [W]::ItemText($lv, [uint32]$ours.pid, $i, 3)
      checked = [W]::RowChecked($lv, $i)
    }
  }
  $rows
}

function Open-Scenario($d, [string]$name, [switch]$MinuteEdge, [switch]$NoRow, [string]$Parent = '', [datetime]$Created = [datetime]::MinValue) {
  $fx = Start-Scenario $name -MinuteEdge:$MinuteEdge -Parent $Parent -Created $Created
  $d.lock_pid = $fx.lock.Id
  $ours = Wait-Until { Get-OurWindow $fx } 20
  if (-not $ours) { $d.error = 'our window did not appear'; return $null }
  $d.detect_ms = [int]((Get-Date) - $fx.t0).TotalMilliseconds
  $row = $null
  if (-not $NoRow) {
    $row = Wait-Until { Get-Rows $ours | Where-Object { $_.process -match "PID $($fx.lock.Id)$" } | Select-Object -First 1 } 15
    if (-not $row) { $d.error = 'lock PID not listed'; return $null }
  }
  @{ fx = $fx; ours = $ours; row = $row }
}

function Get-Idle([int]$id) {
  $perf = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$id"
  $p = Get-Process -Id $id
  [ordered]@{
    private_working_set_kb = [int]($perf.WorkingSetPrivate / 1KB)
    working_set_kb = [int]($p.WorkingSet64 / 1KB)
    handles = $p.HandleCount
    threads = $p.Threads.Count
    cpu_seconds = [math]::Round($p.TotalProcessorTime.TotalSeconds, 3)
  }
}

function Close-Scenario($fx) {
  Stop-Tagged $fx.lock.Id
  Start-Sleep -Milliseconds 300
  $cancelled = $false
  if (-not $fx.trigger.HasExited) {
    try { $cancelled = Invoke-OrigCancel $fx } catch { }
    if ($cancelled) { Start-Sleep -Milliseconds 800 }
  }
  Stop-Tagged $fx.trigger.Id
  $cancelled
}

function Get-StrayWindows {
  $found = @()
  $mine = @($Started) + @(Get-CimInstance Win32_Process -Filter "Name='wdiag.exe'" | Where-Object { $_.CommandLine -like "*$Stamp*" } | ForEach-Object { [int]$_.ProcessId })
  foreach ($w in [W]::Top()) {
    if (-not $w[2]) { continue }
    $pidOf = [int]$w[1]
    $title = [string]$w[4]
    $cls = [string]$w[3]
    $hit = ($title -like '*wdiag-test*') -or ($title -like "*$Root*") -or ($cls -eq 'WdiagDialog' -and $mine -contains $pidOf) -or ($cls -eq 'OperationStatusWindow' -and $mine -contains $pidOf)
    if ($hit) { $found += [pscustomobject]@{ hwnd = $w[0]; pid = $pidOf; class = $cls; title = $title } }
  }
  $found
}

function Close-ExplorerWindows {
  $closed = @()
  try {
    $sh = New-Object -ComObject Shell.Application
    $rootUrl = $Root -replace '\\', '/'
    foreach ($win in @($sh.Windows())) {
      $url = ''
      try { $url = [string]$win.LocationURL } catch { }
      if ($url -like '*wdiag*' -or $url -like "*$rootUrl*") {
        $closed += $url
        try { $win.Quit() } catch { }
      }
    }
  } catch { }
  $closed
}

function Get-RegValue([string]$path, [string]$name) {
  try { (Get-ItemProperty -LiteralPath $path -ErrorAction Stop).$name } catch { $null }
}

function Get-Keys([string]$reg = '') {
  $classes = 'HKCU:\Software\Classes'
  $run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
  $unin = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\wdiag'
  if ($reg) { $classes = "HKCU:\$reg\Classes"; $run = "HKCU:\$reg\Run"; $unin = "HKCU:\$reg\Uninstall\wdiag" }
  [ordered]@{
    run = $run
    uninstall = $unin
    clsid = "$classes\CLSID\$Clsid"
    server = "$classes\CLSID\$Clsid\InprocServer32"
    handler = "$classes\Directory\shellex\CopyHookHandlers\wdiag"
  }
}

function Get-DirListing([string]$dir) {
  if (-not (Test-Path -LiteralPath $dir)) { return $null }
  (Get-ChildItem -LiteralPath $dir -Force -Recurse | ForEach-Object { "$($_.FullName)|$($_.Length)|$($_.LastWriteTimeUtc.Ticks)" }) -join ';'
}

function Get-RealState {
  $k = Get-Keys
  [ordered]@{
    run = Get-RegValue $k.run 'wdiag'
    uninstall_key = Test-Path -LiteralPath $k.uninstall
    clsid_key = Test-Path -LiteralPath $k.clsid
    server = Get-RegValue $k.server '(default)'
    threading = Get-RegValue $k.server 'ThreadingModel'
    handler_key = Test-Path -LiteralPath $k.handler
    handler = Get-RegValue $k.handler '(default)'
    settings_key = if (Test-Path 'HKCU:\Software\wdiag') { ConvertTo-Json (Get-ItemProperty 'HKCU:\Software\wdiag' | Select-Object Network, Language, LastCheck, LatestVersion) -Compress } else { $null }
    legacy_dir = Get-DirListing (Join-Path $env:LOCALAPPDATA 'wdiag')
    programs_dir = Get-DirListing (Join-Path $env:LOCALAPPDATA 'Programs\wdiag')
  }
}

function Set-HookKeys([string]$dll) {
  $k = Get-Keys
  New-Item -Path $k.server -Force | Out-Null
  Set-ItemProperty -LiteralPath $k.server -Name '(default)' -Value $dll
  Set-ItemProperty -LiteralPath $k.server -Name 'ThreadingModel' -Value 'Apartment'
  New-Item -Path $k.handler -Force | Out-Null
  Set-ItemProperty -LiteralPath $k.handler -Name '(default)' -Value $Clsid
}

function Restore-HookKeys($saved) {
  $k = Get-Keys
  if ($saved.clsid_key) {
    New-Item -Path $k.server -Force | Out-Null
    Set-ItemProperty -LiteralPath $k.server -Name '(default)' -Value $saved.server
    if ($null -ne $saved.threading) { Set-ItemProperty -LiteralPath $k.server -Name 'ThreadingModel' -Value $saved.threading }
    else { Remove-ItemProperty -LiteralPath $k.server -Name 'ThreadingModel' -ErrorAction SilentlyContinue }
  } else {
    Remove-Item -LiteralPath $k.clsid -Recurse -Force -ErrorAction SilentlyContinue
  }
  if ($saved.handler_key) {
    New-Item -Path $k.handler -Force | Out-Null
    Set-ItemProperty -LiteralPath $k.handler -Name '(default)' -Value $saved.handler
  } else {
    Remove-Item -LiteralPath $k.handler -Recurse -Force -ErrorAction SilentlyContinue
  }
}

function Test-One([string]$name, [scriptblock]$body) {
  $r = [ordered]@{ name = $name; pass = $false; detail = $null }
  try {
    $d = & $body
    $r.pass = [bool]$d.pass
    $r.detail = $d
  } catch {
    $r.detail = "exception: $($_.Exception.Message)"
  }
  $r
}

function Add-Test([string]$name, [scriptblock]$body) {
  if ($Only.Count -gt 0 -and $Only -notcontains $name) { return }
  $summary.tests += Test-One $name $body
}

function Use-Clipboard([scriptblock]$op) {
  for ($i = 0; $i -lt 20; $i++) {
    try { return (& $op) } catch { Start-Sleep -Milliseconds 50 }
  }
  $null
}

function Click([IntPtr]$hwnd, [int]$id) {
  [W]::PostMessage([W]::GetDlgItem($hwnd, $id), 0xF5, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
}

function Confirm-Terminate($ours, $row, $d = $null) {
  $lv = [W]::GetDlgItem($ours.hwnd, 104)
  [W]::SetState($lv, [uint32]$ours.pid, $row.index, 0x2000, 0xF000)
  Start-Sleep -Milliseconds 300
  if ($d) {
    $d.checked = [W]::RowChecked($lv, $row.index)
    $d.terminate_enabled = [W]::IsWindowEnabled([W]::GetDlgItem($ours.hwnd, 201))
  }
  Click $ours.hwnd 201
  $dlg = Wait-Until { Get-Owned '#32770' $ours.pid } 8
  if (-not $dlg) { return $false }
  [W]::PostMessage([W]::GetDlgItem([IntPtr]$dlg[0], 6), 0xF5, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $true
}


$ServerScript = @'
param([int]$Port, [string]$Dir, [string]$Log, [string]$ModeFile)
$l = New-Object System.Net.HttpListener
$l.Prefixes.Add("http://127.0.0.1:$Port/")
$l.Start()
$parked = New-Object System.Collections.ArrayList
while ($l.IsListening) {
  $c = $l.GetContext()
  $req = $c.Request
  $res = $c.Response
  $path = $req.Url.AbsolutePath
  $mode = ''
  if (Test-Path -LiteralPath $ModeFile) { $mode = (Get-Content -Raw -LiteralPath $ModeFile).Trim() }
  $inm = [string]$req.Headers['If-None-Match']
  $names = ($req.Headers.AllKeys -join ',')
  $status = 200
  if ($mode -eq 'hang') {
    Add-Content -LiteralPath $Log -Value "$(Get-Date -Format o)|HANG|$path|0|inm=$inm|ua=$($req.UserAgent)|hdr=$names"
    [void]$parked.Add($c)
    continue
  }
  $file = Join-Path $Dir (($path.TrimStart('/')) -replace '/', '\')
  if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
    $status = 404
    $res.StatusCode = 404
  } else {
    $bytes = [System.IO.File]::ReadAllBytes($file)
    $etag = '"' + $bytes.Length + '-' + [System.IO.File]::GetLastWriteTimeUtc($file).Ticks + '"'
    if ($inm -eq $etag) {
      $status = 304
      $res.StatusCode = 304
    } else {
      $res.StatusCode = 200
      $res.Headers.Add('ETag', $etag)
      $res.ContentLength64 = $bytes.Length
      $res.OutputStream.Write($bytes, 0, $bytes.Length)
    }
  }
  Add-Content -LiteralPath $Log -Value "$(Get-Date -Format o)|$($req.HttpMethod)|$path|$status|inm=$inm|ua=$($req.UserAgent)|hdr=$names"
  $res.Close()
}
'@

function Quote-Args([string[]]$list) {
  @($list | ForEach-Object { if ($_ -match '\s') { '"' + $_ + '"' } else { $_ } })
}

function Ensure-Server {
  if ($script:Srv) { return }
  $ctl = Join-Path $Work 'srvctl'
  $dir = Join-Path $Work 'srv'
  New-Item -ItemType Directory -Force $ctl, $dir, (Join-Path $dir 'lang'), (Join-Path $dir 'repos\wewesss\wdiag\releases'), (Join-Path $dir 'wewesss\wdiag\releases\download') | Out-Null
  $probe = New-Object System.Net.Sockets.TcpListener ([System.Net.IPAddress]::Loopback), 0
  $probe.Start()
  $port = $probe.LocalEndpoint.Port
  $probe.Stop()
  $script = Join-Path $ctl 'server.ps1'
  Set-Content -Path $script -Value $ServerScript -Encoding UTF8
  $log = Join-Path $ctl 'requests.log'
  $mode = Join-Path $ctl 'mode.txt'
  Set-Content -Path $log -Value @() -Encoding ASCII
  $p = Start-Tagged "& '$script' -Port $port -Dir '$dir' -Log '$log' -ModeFile '$mode'" $null
  $up = Wait-Until { try { $c = New-Object System.Net.Sockets.TcpClient('127.0.0.1', $port); $c.Close(); $true } catch { $false } } 15
  if (-not $up) { throw 'test HTTP server did not start' }
  $script:Srv = @{ port = $port; base = "http://127.0.0.1:$port"; dir = $dir; log = $log; mode = $mode; proc = $p }
}

function Get-ServerLines { @(Get-Content -LiteralPath $script:Srv.log -ErrorAction SilentlyContinue | Where-Object { $_ }) }
function Set-ServerMode([string]$mode) { Set-Content -Path $script:Srv.mode -Value $mode -Encoding ASCII }

function Set-Latest([string]$tag) {
  Set-Content -Path (Join-Path $script:Srv.dir 'repos\wewesss\wdiag\releases\latest') -Value "{`"url`":`"x`",`"tag_name`":`"$tag`",`"name`":`"$tag`",`"draft`":false}" -Encoding ASCII
}

function Get-Minisign {
  $c = Get-Command minisign -ErrorAction SilentlyContinue
  if ($c) { return $c.Source }
  $alt = Join-Path $env:LOCALAPPDATA 'Microsoft\WinGet\Links\minisign.exe'
  if (Test-Path $alt) { return $alt }
  $null
}

function Invoke-Minisign([string]$arguments) {
  $ms = Get-Minisign
  if (-not $ms) { throw 'minisign is not installed (winget install minisign)' }
  $p = Start-Process $ms -ArgumentList $arguments -Wait -PassThru -WindowStyle Hidden
  $p.ExitCode
}

function New-TestKey([string]$name) {
  $dir = Join-Path $Work 'keys'
  New-Item -ItemType Directory -Force $dir | Out-Null
  $pub = Join-Path $dir "$name.pub"
  $key = Join-Path $dir "$name.key"
  $code = Invoke-Minisign "-G -W -f -p `"$pub`" -s `"$key`""
  if ($code -ne 0) { throw "minisign key generation failed: $code" }
  @{ pub = $pub; key = $key }
}

function Publish-Release([string]$tag, [string]$exeSource, [hashtable]$key, [string]$comment, [switch]$Tamper) {
  $dir = Join-Path $script:Srv.dir "wewesss\wdiag\releases\download\$tag"
  New-Item -ItemType Directory -Force $dir | Out-Null
  $exe = Join-Path $dir 'wdiag.exe'
  Copy-Item $exeSource $exe -Force
  Remove-Item "$exe.minisig" -Force -ErrorAction SilentlyContinue
  $code = Invoke-Minisign "-S -s `"$($key.key)`" -m `"$exe`" -x `"$exe.minisig`" -t `"$comment`""
  if ($code -ne 0) { throw "minisign signing failed: $code" }
  if ($Tamper) {
    $fs = [System.IO.File]::Open($exe, 'Append')
    $fs.WriteByte(0)
    $fs.Close()
  }
}

function New-TestEnv([string]$name) {
  $reg = "Software\wdiag-test-$name-$Stamp"
  $e = @{ name = $name; inst = (Join-Path $Root "t-$name-$Stamp"); reg = $reg; log = (Join-Path $Work "$name.log") }
  Set-Content -Path $e.log -Value @() -Encoding ASCII
  $e
}

function Set-TestSetting($e, [string]$name, $value, [string]$kind = 'DWord') {
  $path = "HKCU:\$($e.reg)\wdiag"
  if (-not (Test-Path $path)) { New-Item -Path $path -Force | Out-Null }
  New-ItemProperty -LiteralPath $path -Name $name -Value $value -PropertyType $kind -Force | Out-Null
}

function Get-TestSetting($e, [string]$name) { Get-RegValue "HKCU:\$($e.reg)\wdiag" $name }

function Get-NetArgs { @('--update-base-url', $script:Srv.base, '--lang-base-url', ($script:Srv.base + '/lang')) }

function Get-EnvArgs($e) {
  @('--install-root', $e.inst, '--reg-root', $e.reg, '--only-name-prefix', $Prefix, '--test-hint-dir', $SrcDir, '--test-log', $e.log) + (Get-NetArgs)
}

function Start-TestWatcher($e, [string]$PubKey = '') {
  $a = @('--watch', '--quiet', '--no-explorer-restart') + (Get-EnvArgs $e)
  if ($PubKey) { $a += @('--update-pubkey', $PubKey) }
  $p = Start-Process $Exe -ArgumentList (Quote-Args $a) -WindowStyle Hidden -PassThru
  $null = $p.Handle
  $script:TestWatchers.Add($p.Id)
  Start-Sleep -Milliseconds 700
  $p
}

function Install-TestEnv($e, [string]$PubKey = '', [string]$From = '') {
  $a = @('--quiet', '--no-explorer-restart') + (Get-EnvArgs $e)
  if ($PubKey) { $a += @('--update-pubkey', $PubKey) }
  Invoke-Exe $(if ($From) { $From } else { $Exe }) $a 40
}

function Remove-TestEnv($e) {
  Invoke-Exe $Exe (@('--uninstall', '--quiet', '--no-explorer-restart', '--install-root', $e.inst, '--reg-root', $e.reg)) 40 | Out-Null
  Stop-InstalledUnder $e.inst
  Remove-Item -LiteralPath "HKCU:\$($e.reg)" -Recurse -Force -ErrorAction SilentlyContinue
  if (Test-Path $e.inst) { Start-Sleep -Milliseconds 500; Remove-Item -LiteralPath $e.inst -Recurse -Force -ErrorAction SilentlyContinue }
}

function Stop-TestWatcher($p) {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
}

function Get-LogLines($e) { @(Get-Content -LiteralPath $e.log -ErrorAction SilentlyContinue | Where-Object { $_ }) }
function Count-Log($e, [string]$pattern) { @(Get-LogLines $e | Where-Object { $_ -match $pattern }).Count }

function Get-TrayWindow([int]$procId) { Get-Owned 'WdiagTray' $procId }

function Send-TrayCommand($win, [int]$id) { [W]::PostMessage([IntPtr]$win[0], 0x111, [IntPtr]$id, [IntPtr]::Zero) | Out-Null }

function Open-TrayMenu($win, [int]$procId) {
  [W]::PostMessage([IntPtr]$win[0], 0x8030, [IntPtr]1, [IntPtr]0x205) | Out-Null
  $m = Wait-Until { Get-Owned '#32768' $procId } 5
  if (-not $m) { return $null }
  $h = [W]::SendMessage([IntPtr]$m[0], 0x1E1, [IntPtr]::Zero, [IntPtr]::Zero)
  @{ win = [IntPtr]$m[0]; hmenu = $h; items = @([W]::MenuItems($h)) }
}

function Close-TrayMenu($menu, [int]$procId) {
  if (-not $menu) { return }
  [W]::PostMessage($menu.win, 0x100, [IntPtr]0x1B, [IntPtr]0) | Out-Null
  Wait-Until { -not (Get-Owned '#32768' $procId) } 3 | Out-Null
}

function Get-MenuEntry($menu, [int]$id) {
  foreach ($line in $menu.items) {
    $f = $line -split '\|', 4
    if ([int]$f[1] -eq $id) { return @{ pos = [int]$f[0]; id = [int]$f[1]; state = [uint32]$f[2]; text = $f[3] } }
  }
  $null
}

function Ensure-FakeTray {
  if (-not $script:FakeTray) { $script:FakeTray = New-Object FakeTray }
  $script:FakeTray.Reset()
}

function Wait-TrayMessages([int]$nim, [int]$count, [double]$timeout = 10) {
  [bool](Wait-Until { @($script:FakeTray.Snapshot() | Where-Object { $_ -eq $nim }).Count -ge $count } $timeout)
}

function Get-UiLanguageBase {
  $l = [W]::PreferredUi()
  if ($l.Length -gt 0) { ($l[0] -split '-')[0] } else { 'en' }
}

function Get-ModuleNames([int]$procId) {
  try { @((Get-Process -Id $procId -ErrorAction Stop).Modules | ForEach-Object { $_.ModuleName.ToLower() }) } catch { @() }
}

function Get-OurButtonText($ours, [int]$id) { [W]::CtlText([W]::GetDlgItem($ours.hwnd, $id)) }

function Finish-Scenario($d, $s) {
  Click $s.ours.hwnd 2
  $d.ui_exited = Wait-Gone $s.ours.pid 10
  Close-Scenario $s.fx | Out-Null
}

function Get-DialogCheckbox([IntPtr]$hwnd) {
  $root = $AE::FromHandle($hwnd)
  $cond = New-Object System.Windows.Automation.PropertyCondition($AE::ControlTypeProperty, [System.Windows.Automation.ControlType]::CheckBox)
  $root.FindFirst($Scope::Descendants, $cond)
}

function Get-ToggleState($cb) {
  [string]$cb.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Current.ToggleState
}

$Scenarios = New-Object System.Collections.Generic.List[object]
$script:TestWatchers = New-Object System.Collections.Generic.List[int]
$script:Srv = $null
$script:FakeTray = $null
$expected = if ($Only.Count -gt 0) { $Only.Count } else { $AllTests.Count }
$summary = [ordered]@{ stamp = $Stamp; tests = @(); idle = $null; binary_bytes = $null; real_state_unchanged = $null; hook_keys_restored = $null; windows_found_at_end = @(); windows_closed_explorer = @(); windows_left = @(); pass = $false }
$watcher = $null
$savedHook = $null
$realBefore = $null
$clipSaved = $null
try {
  foreach ($n in $Only) { if ($AllTests -notcontains $n) { throw "unknown scenario: $n" } }
  if (-not $SkipBuild) { Invoke-Build }
  $summary.binary_bytes = (Get-Item $Exe).Length
  $realBefore = Get-RealState
  New-Item -ItemType Directory -Force $SrcDir, $DstDir | Out-Null
  Ensure-Server
  $watcherArgs = @('--watch', '--install-root', (Join-Path $Root "watch-$Stamp"), '--reg-root', "Software\wdiag-test-watch-$Stamp", '--only-name-prefix', $Prefix, '--test-hint-dir', $SrcDir) + (Get-NetArgs)
  $watcher = Start-Process $Exe -ArgumentList $watcherArgs -WindowStyle Hidden -PassThru
  Start-Sleep -Seconds 1
  if ($watcher.HasExited) { throw 'test watcher exited at start: another wdiag watcher already owns the instance' }
  $startIdle = if ($IdleSec -gt 0) { Get-Idle $watcher.Id }

  Add-Test 'positive' {
    $name = "$($Prefix)e2e-$Stamp-a"
    $d = [ordered]@{ pass = $false }
    $s = Open-Scenario $d $name
    if (-not $s) { return $d }
    $fx = $s.fx
    $orig = Get-OrigWins $fx
    $d.original_hidden = ($orig.Count -ge 1) -and ((Get-OrigVisible $fx) -eq 0)
    $d.row = $s.row
    $d.reason_ok = ($s.row.reason -match 'r.pertoire ouvert') -or ($s.row.reason -match 'open directory')
    if (-not (Confirm-Terminate $s.ours $s.row $d)) { $d.error = 'confirmation box did not appear'; return $d }
    $d.moved = [bool](Wait-Until { (Test-Path (Join-Path $DstDir $name)) -and -not (Test-Path (Join-Path $SrcDir $name)) } 10)
    $d.lock_gone = $fx.lock.HasExited
    $d.ui_exited = Wait-Gone $s.ours.pid 12
    $d.tile_gone = -not (Get-OrigTile $fx -ForceShow)
    $d.pass = $d.original_hidden -and $d.reason_ok -and $d.checked -and $d.terminate_enabled -and $d.moved -and $d.lock_gone -and $d.ui_exited -and $d.tile_gone
    $d
  }

  Add-Test 'crash-recovery' {
    $d = [ordered]@{ pass = $false }
    $s = Open-Scenario $d "$($Prefix)e2e-$Stamp-b" -NoRow
    if (-not $s) { return $d }
    $fx = $s.fx
    $hiddenBefore = @(Get-OrigWins $fx | Where-Object { $_[2] -eq 0 }).Count -ge 1
    Start-Sleep -Milliseconds 1500
    $t0 = Get-Date
    Stop-Process -Id $s.ours.pid -Force
    $vis = Wait-Until { (Get-OrigVisible $fx) -ge 1 } 5 50
    $d.original_hidden_before_kill = $hiddenBefore
    $d.restored_ms = if ($vis) { [int]((Get-Date) - $t0).TotalMilliseconds } else { $null }
    Start-Sleep -Milliseconds 1500
    $d.no_respawn = -not (Get-OurWindow $fx)
    $d.tile_still_there = [bool](Get-OrigTile $fx)
    $d.pass = $hiddenBefore -and [bool]$vis -and ($d.restored_ms -le 2000) -and $d.no_respawn -and $d.tile_still_there
    $d.cancelled_by_test = Close-Scenario $fx
    $d
  }

  Add-Test 'negative' {
    $fx = Start-Scenario "other-e2e-$Stamp"
    $d = [ordered]@{ pass = $false }
    $o = Wait-Until { Get-OrigTile $fx } 20
    if (-not $o) { $d.error = 'dialog tile did not appear'; return $d }
    Start-Sleep -Seconds 5
    $d.our_window = [bool](Get-OurWindow $fx)
    $d.ui_process = @(Get-UiProcess $fx).Count
    $d.original_visible = (Get-OrigVisible $fx) -ge 1
    $d.tile_still_there = [bool](Get-OrigTile $fx)
    $d.pass = (-not $d.our_window) -and ($d.ui_process -eq 0) -and $d.original_visible -and $d.tile_still_there
    $d.cancelled_by_test = Close-Scenario $fx
    $d
  }

  Add-Test 'retry-blocked-then-cancel' {
    $name = "$($Prefix)e2e-$Stamp-c"
    $d = [ordered]@{ pass = $false }
    $s = Open-Scenario $d $name -MinuteEdge
    if (-not $s) { return $d }
    $fx = $s.fx
    $ours = $s.ours
    Click $ours.hwnd 202
    $status = [W]::GetDlgItem($ours.hwnd, 103)
    $blocked = Wait-Until { (([W]::CtlText($status)) -match 'bloqu|blocked') -and [W]::IsWindowEnabled([W]::GetDlgItem($ours.hwnd, 202)) } 15 200
    $d.still_blocked_message = [bool]$blocked
    $d.our_window_alive = [bool](Get-Process -Id $ours.pid -ErrorAction SilentlyContinue)
    $d.original_hidden_again = (Get-OrigVisible $fx) -eq 0
    $d.lock_pid_still_listed = [bool]($s.row.process) -and (@(Get-Rows $ours | Where-Object { $_.process -match "PID $($fx.lock.Id)$" }).Count -eq 1)
    Click $ours.hwnd 2
    $d.ui_exited = Wait-Gone $ours.pid 10
    $d.tile_gone = [bool](Wait-Until { -not (Get-OrigTile $fx -ForceShow) } 6 300)
    $d.item_kept_in_src = Test-Path (Join-Path $SrcDir $name)
    $d.pass = $d.still_blocked_message -and $d.our_window_alive -and $d.original_hidden_again -and $d.lock_pid_still_listed -and $d.ui_exited -and $d.tile_gone -and $d.item_kept_in_src
    $d
  }

  Add-Test 'status-panel' {
    $name = "$($Prefix)e2e-$Stamp-d"
    $d = [ordered]@{ pass = $false }
    $s = Open-Scenario $d $name
    if (-not $s) { return $d }
    $fx = $s.fx
    $ours = $s.ours
    $origHwnd = [IntPtr](Get-OrigWins $fx | Select-Object -First 1)[0]
    $d.full_rect = [W]::Rect($ours.hwnd)
    $d.orig_rect_hidden = [W]::Rect($origHwnd)
    if (-not (Confirm-Terminate $ours $s.row)) { $d.error = 'confirmation box did not appear'; return $d }
    $panel = $null
    $doneText = $null
    $doneAt = $null
    $end = (Get-Date).AddSeconds(25)
    while ((Get-Date) -lt $end) {
      $w = Get-Owned 'WdiagDialog' $ours.pid
      if ($w) {
        $text = [W]::CtlText([W]::GetDlgItem([IntPtr]$w[0], 103))
        if (-not $panel -and $text -match 'cours|progress') {
          $panel = [ordered]@{
            text = $text
            rect = [W]::Rect([IntPtr]$w[0])
            orig_alive = [W]::IsWindow($origHwnd)
            orig_visible = [W]::IsWindowVisible($origHwnd)
            orig_visual = [W]::VisualRect($origHwnd)
            close_button_visible = [W]::IsWindowVisible([W]::GetDlgItem([IntPtr]$w[0], 205))
            list_visible = [W]::IsWindowVisible([W]::GetDlgItem([IntPtr]$w[0], 104))
          }
        }
        if ($text -match '(?m)^(Termin.|Done)\s*$') { $doneText = $text; $doneAt = Get-Date; break }
      } elseif ($panel) { break }
      Start-Sleep -Milliseconds 40
    }
    $d.panel = $panel
    $d.final_text = $doneText
    if ($panel) {
      $p = $panel.rect
      $ref = if ($panel.orig_visual -and ($panel.orig_visual[2] - $panel.orig_visual[0]) -gt 0) { $panel.orig_visual } else { $null }
      $d.reference = if ($ref) { 'dwm-visual-bounds' } else { 'none' }
      $d.panel_width = $p[2] - $p[0]
      $d.panel_height = $p[3] - $p[1]
      if ($ref) {
        $d.dx_left = $p[0] - $ref[0]
        $d.dy_below = $p[1] - $ref[3]
        $d.dw = ($p[2] - $p[0]) - ($ref[2] - $ref[0])
        $d.docked_below = ([math]::Abs($d.dx_left) -le 3) -and ([math]::Abs($d.dy_below) -le 3) -and ([math]::Abs($d.dw) -le 3)
      } else {
        $o = $d.orig_rect_hidden
        $d.dx_left = $p[0] - $o[0]
        $d.dy_below = $p[1] - $o[3]
        $d.dw = ($p[2] - $p[0]) - ($o[2] - $o[0])
        $d.docked_below = ([math]::Abs($d.dx_left) -le 16) -and ($d.dy_below -ge -16) -and ($d.dy_below -le 16) -and ([math]::Abs($d.dw) -le 32)
      }
      $d.head_line_ok = $panel.text -match '\(PID \d+\) termin|\(PID \d+\) ended'
      $d.compact = ($d.panel_height -lt ($d.full_rect[3] - $d.full_rect[1]) / 2) -and $panel.close_button_visible -and (-not $panel.list_visible)
    }
    $d.reached_done = [bool]$doneText
    $closed = Wait-Gone $ours.pid 8
    $d.closed_after_done_ms = if ($closed -and $doneAt) { [int]((Get-Date) - $doneAt).TotalMilliseconds } else { $null }
    $d.moved = (Test-Path (Join-Path $DstDir $name)) -and -not (Test-Path (Join-Path $SrcDir $name))
    $d.lock_gone = $fx.lock.HasExited
    $d.pass = [bool]$panel -and $d.docked_below -and $d.head_line_ok -and $d.compact -and $d.reached_done -and $closed -and ($d.closed_after_done_ms -ge 1500) -and $d.moved -and $d.lock_gone
    $d
  }

  Add-Test 'single-file' {
    $name = "$($Prefix)file-$Stamp.txt"
    $dir = Join-Path $SrcDir 'files'
    $file = Join-Path $dir $name
    $d = [ordered]@{ pass = $false }
    New-Item -ItemType Directory -Force $dir | Out-Null
    Set-Content -Path $file -Value 'wdiag-test'
    # Modified long after its creation, so only the modification date shown in the tile can match.
    (Get-Item $file).CreationTime = (Get-Date).AddDays(-3)
    $fx = @{ name = $name; dir = $file }
    $fx.lock = Start-Tagged "`$f = [IO.File]::Open('$file', 'Open', 'ReadWrite', 'ReadWrite'); Start-Sleep 600" $null
    $d.locked = [bool](Wait-Until { try { [IO.File]::Open($file, 'Open', 'Read', 'None').Dispose(); $false } catch { $true } } 10)
    $fx.trigger = Start-Tagged "`$s = New-Object -ComObject Shell.Application; `$s.NameSpace('$DstDir').MoveHere('$file', 0); Start-Sleep 600" $null -Sta
    $Scenarios.Add($fx)
    $ours = Wait-Until { Get-OurWindow $fx } 20
    if (-not $ours) { $d.error = 'our window did not appear'; return $d }
    $d.shown_path = [W]::CtlText([W]::GetDlgItem($ours.hwnd, 102))
    $d.exact_path = ($d.shown_path -eq $file)
    $row = Wait-Until { Get-Rows $ours | Where-Object { $_.process -match "PID $($fx.lock.Id)$" } | Select-Object -First 1 } 15
    if (-not $row) { $d.error = 'lock PID not listed'; return $d }
    if (-not (Confirm-Terminate $ours $row $d)) { $d.error = 'confirmation box did not appear'; return $d }
    $d.moved = [bool](Wait-Until { (Test-Path (Join-Path $DstDir $name)) -and -not (Test-Path $file) } 10)
    $d.lock_gone = $fx.lock.HasExited
    $d.ui_exited = Wait-Gone $ours.pid 12
    $d.pass = $d.locked -and $d.exact_path -and $d.checked -and $d.moved -and $d.lock_gone -and $d.ui_exited
    $d
  }

  Add-Test 'path-unknown' {
    $name = "$($Prefix)hidden-$Stamp.txt"
    $dir = Join-Path $SrcDir 'hidden'
    $file = Join-Path $dir $name
    $d = [ordered]@{ pass = $false }
    New-Item -ItemType Directory -Force $dir | Out-Null
    Set-Content -Path $file -Value 'wdiag-test'
    $fx = @{ name = $name; dir = $file }
    $script = Join-Path $Work 'hidden-lock.ps1'
    Set-Content -Path $script -Encoding UTF8 -Value (@'
$ErrorActionPreference = 'Stop'
Add-Type -Namespace WdiagProbe -Name Sec -MemberDefinition @"
[DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)] public static extern bool ConvertStringSecurityDescriptorToSecurityDescriptorW(string text, uint revision, out IntPtr descriptor, IntPtr size);
[DllImport("advapi32.dll", SetLastError = true)] public static extern bool SetKernelObjectSecurity(IntPtr handle, uint information, IntPtr descriptor);
[DllImport("kernel32.dll")] public static extern IntPtr GetCurrentProcess();
"@
$sd = [IntPtr]::Zero
if (-not [WdiagProbe.Sec]::ConvertStringSecurityDescriptorToSecurityDescriptorW('D:(D;;0x40;;;WD)(A;;GA;;;WD)', 1, [ref]$sd, [IntPtr]::Zero)) { exit 1 }
if (-not [WdiagProbe.Sec]::SetKernelObjectSecurity([WdiagProbe.Sec]::GetCurrentProcess(), 4, $sd)) { exit 1 }
$f = [IO.File]::Open('__FILE__', 'Open', 'ReadWrite', 'ReadWrite')
Start-Sleep 600
'@.Replace('__FILE__', $file))
    $fx.lock = Start-Tagged "& ([scriptblock]::Create((Get-Content -Raw '$script')))" $null
    $d.locked = [bool](Wait-Until { try { [IO.File]::Open($file, 'Open', 'Read', 'None').Dispose(); $false } catch { $true } } 30)
    $fx.trigger = Start-Tagged "`$s = New-Object -ComObject Shell.Application; `$s.NameSpace('$DstDir').MoveHere('$file', 0); Start-Sleep 600" $null -Sta
    $Scenarios.Add($fx)
    $ours = Wait-Until { Get-OurWindow $fx } 20
    if (-not $ours) { $d.error = 'our window did not appear'; return $d }
    $admin = [W]::GetDlgItem($ours.hwnd, 207)
    $d.shown_path = [W]::CtlText([W]::GetDlgItem($ours.hwnd, 102))
    $d.path_unknown = ($d.shown_path -match '^\(')
    $d.no_rows = (@(Get-Rows $ours).Count -eq 0)
    $d.admin_scan_enabled = [W]::IsWindowEnabled($admin)
    $d.terminate_disabled = -not [W]::IsWindowEnabled([W]::GetDlgItem($ours.hwnd, 201))
    $d.original_hidden = (@(Get-OrigWins $fx).Count -ge 1) -and ((Get-OrigVisible $fx) -eq 0)
    Click $ours.hwnd 202
    $d.retry_started = [bool](Wait-Until { -not [W]::IsWindowEnabled($admin) } 3 20)
    $d.admin_scan_enabled_again = [bool](Wait-Until { [W]::IsWindowEnabled($admin) } 10)
    $d.window_still_there = [bool](Get-OurWindow $fx)
    Stop-Tagged $fx.lock.Id
    $d.lock_gone = Wait-Gone $fx.lock.Id 10
    Click $ours.hwnd 202
    $d.moved = [bool](Wait-Until { (Test-Path (Join-Path $DstDir $name)) -and -not (Test-Path $file) } 12)
    $d.ui_exited = Wait-Gone $ours.pid 12
    $d.pass = $d.locked -and $d.path_unknown -and $d.no_rows -and $d.admin_scan_enabled -and $d.terminate_disabled -and $d.original_hidden -and $d.retry_started -and $d.admin_scan_enabled_again -and $d.window_still_there -and $d.lock_gone -and $d.moved -and $d.ui_exited
    $d
  }

  Add-Test 'context-menu' {
    $d = [ordered]@{ pass = $false }
    $s = Open-Scenario $d "$($Prefix)e2e-$Stamp-e"
    if (-not $s) { return $d }
    $ours = $s.ours
    $lv = [W]::GetDlgItem($ours.hwnd, 104)
    [W]::SetState($lv, [uint32]$ours.pid, $s.row.index, 0x3, 0x3)
    Start-Sleep -Milliseconds 300
    $script:clipSaved = [pscustomobject]@{ any = [W]::ClipHasAny(); text = (Use-Clipboard { Get-Clipboard -Raw }) }
    Use-Clipboard { Set-Clipboard -Value 'wdiag-e2e-sentinel' } | Out-Null
    [W]::PostMessage($lv, 0x7B, $lv, [IntPtr](-1)) | Out-Null
    $menu = Wait-Until { Get-Owned '#32768' $ours.pid } 5
    $d.menu_opened = [bool]$menu
    if ($menu) {
      $hmenu = [W]::SendMessage([IntPtr]$menu[0], 0x1E1, [IntPtr]::Zero, [IntPtr]::Zero)
      $d.menu_items = if ($hmenu -ne [IntPtr]::Zero) { [W]::GetMenuItemCount($hmenu) } else { -1 }
      [W]::PostMessage([IntPtr]$menu[0], 0x100, [IntPtr]0x28, [IntPtr]0) | Out-Null
      [W]::PostMessage([IntPtr]$menu[0], 0x100, [IntPtr]0x0D, [IntPtr]0) | Out-Null
    }
    $want = [string]$s.fx.lock.Id
    $copied = Wait-Until { (Use-Clipboard { Get-Clipboard -Raw }) -eq $want } 3
    $d.copied_via_menu_keys = [bool]$copied
    if (-not $copied) {
      if ($menu) { [W]::PostMessage([IntPtr]$menu[0], 0x100, [IntPtr]0x1B, [IntPtr]0) | Out-Null }
      Start-Sleep -Milliseconds 300
      [W]::PostMessage($ours.hwnd, 0x111, [IntPtr]301, [IntPtr]::Zero) | Out-Null
      Wait-Until { (Use-Clipboard { Get-Clipboard -Raw }) -eq $want } 3 | Out-Null
    }
    $d.clipboard = Use-Clipboard { Get-Clipboard -Raw }
    $d.menu_closed = [bool](Wait-Until { -not (Get-Owned '#32768' $ours.pid) } 3)
    Click $ours.hwnd 2
    $d.ui_exited = Wait-Gone $ours.pid 10
    $d.pass = $d.menu_opened -and ($d.menu_items -eq 5) -and ($d.clipboard -eq $want) -and $d.menu_closed -and $d.ui_exited
    $d
  }

  if ($IdleSec -gt 0) {
    Start-Sleep -Seconds $IdleSec
    $summary.idle = [ordered]@{ after_start = $startIdle; after_idle = (Get-Idle $watcher.Id); idle_seconds = $IdleSec }
  }
  Stop-Process -Id $watcher.Id -Force
  $watcher = $null

  Add-Test 'elevated-kill' {
    $d = [ordered]@{ pass = $false }
    $lock = Start-Tagged 'Start-Sleep 600' $null
    Start-Sleep -Milliseconds 1200
    $created = (Get-Process -Id $lock.Id).StartTime.ToFileTime()
    $d.no_args = Invoke-Exe $Exe @('--elevated-kill') 15
    $d.protected_pid = Invoke-Exe $Exe @('--elevated-kill', '4:0') 15
    $d.wrong_creation = Invoke-Exe $Exe @('--elevated-kill', "$($lock.Id):$($created + 1)") 15
    $d.alive_after_refusal = -not $lock.HasExited
    $d.right_creation = Invoke-Exe $Exe @('--elevated-kill', "$($lock.Id):$created") 15
    $d.killed = [bool](Wait-Until { $lock.HasExited } 5)
    $d.pass = ($d.no_args -eq 2) -and ($d.protected_pid -eq 1) -and ($d.wrong_creation -eq 1) -and $d.alive_after_refusal -and ($d.right_creation -eq 0) -and $d.killed
    $d
  }

  Add-Test 'elevated-scan' {
    $d = [ordered]@{ pass = $false }
    $fx = New-Fixture "$($Prefix)e2e-$Stamp-scan"
    $lock = Start-Tagged 'Start-Sleep 600' $fx.dir
    Start-Sleep -Milliseconds 1200
    $recv = New-Object Recv
    try {
      $handle = '{0:x}' -f $recv.Handle.ToInt64()
      $p = Start-Process $Exe -ArgumentList '--elevated-scan', $fx.dir, '--reply', $handle -PassThru -WindowStyle Hidden
      $null = $p.Handle
      $end = (Get-Date).AddSeconds(30)
      while (-not $p.HasExited -and (Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
      [System.Windows.Forms.Application]::DoEvents()
      $d.exit_code = if ($p.HasExited) { $p.ExitCode } else { $null }
      $d.messages = $recv.Got.Count
      if ($recv.Got.Count -eq 1) {
        $d.tag = $recv.Tags[0]
        $f = [Text.Encoding]::UTF8.GetString($recv.Got[0]) -split "`0"
        $d.header = $f[0..4] -join ' '
        $d.path = $f[-1]
        $recs = @(for ($i = 0; $i -lt [int]$f[4]; $i++) { if ($f[5 + 10 * $i] -eq "$($lock.Id)") { $i } })
        $d.lock_listed = $recs.Count -eq 1
        if ($recs.Count -eq 1) { $d.lock_record_kinds = [int]$f[5 + 10 * $recs[0] + 4] }
      }
    } finally { $recv.DestroyHandle() }
    $d.pass = ($d.exit_code -eq 0) -and ($d.messages -eq 1) -and ($d.tag -eq 1396984919) -and ($d.header -like 'WDIAG-SCAN 2 *') -and ($d.path -eq $fx.dir) -and $d.lock_listed -and (($d.lock_record_kinds -band 1) -eq 1)
    $d
  }

  Add-Test 'elevated-find' {
    $d = [ordered]@{ pass = $false }
    $name = "$($Prefix)find-$Stamp.txt"
    $dir = Join-Path $SrcDir 'find'
    $file = Join-Path $dir $name
    New-Item -ItemType Directory -Force $dir | Out-Null
    Set-Content -Path $file -Value 'wdiag-test'
    $lock = Start-Tagged "`$f = [IO.File]::Open('$file', 'Open', 'ReadWrite', 'ReadWrite'); Start-Sleep 600" $null
    $d.locked = [bool](Wait-Until { try { [IO.File]::Open($file, 'Open', 'Read', 'None').Dispose(); $false } catch { $true } } 10)
    $title = "Suppression d'un $([char]0xE9)l$([char]0xE9)ment de find"
    $digits = '12' + (Get-Item $file).LastWriteTime.ToString('ddMMyyyyHHmm')
    $recv = New-Object Recv
    try {
      $handle = '{0:x}' -f $recv.Handle.ToInt64()
      function Invoke-Find([string]$item) {
        $hex = -join ([Text.Encoding]::UTF8.GetBytes("$title`0$item`0$digits") | ForEach-Object { '{0:x2}' -f $_ })
        $p = Start-Process $Exe -ArgumentList '--elevated-find', $hex, '--reply', $handle -PassThru -WindowStyle Hidden
        $null = $p.Handle
        $end = (Get-Date).AddSeconds(30)
        while (-not $p.HasExited -and (Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
        [System.Windows.Forms.Application]::DoEvents()
        if ($p.HasExited) { $p.ExitCode } else { $null }
      }
      $d.exit_code = Invoke-Find $name
      $d.messages = $recv.Got.Count
      if ($recv.Got.Count -eq 1) {
        $f = [Text.Encoding]::UTF8.GetString($recv.Got[0]) -split "`0"
        $d.path = $f[-1]
        $recs = @(for ($i = 0; $i -lt [int]$f[4]; $i++) { if ($f[5 + 10 * $i] -eq "$($lock.Id)") { $i } })
        $d.lock_listed = $recs.Count -eq 1
      }
      $d.nobody_exit_code = Invoke-Find "$($Prefix)nobody.txt"
      $d.nobody_new_messages = $recv.Got.Count - $d.messages
    } finally { $recv.DestroyHandle() }
    $d.pass = $d.locked -and ($d.exit_code -eq 0) -and ($d.messages -eq 1) -and ($d.path -eq $file) -and $d.lock_listed -and ($d.nobody_exit_code -eq 3) -and ($d.nobody_new_messages -eq 0)
    $d
  }

  Add-Test 'install' {
    $inst = Join-Path $Root "install-$Stamp"
    $reg = "Software\wdiag-test-$Stamp"
    $d = [ordered]@{ pass = $false; install_root = $inst; reg_root = $reg }
    $common = @('--quiet', '--no-explorer-restart', '--install-root', $inst, '--reg-root', $reg, '--only-name-prefix', $Prefix)
    $watcherArgs = @('--install-root', $inst, '--only-name-prefix', $Prefix)
    $k = Get-Keys $reg
    $exeInst = Join-Path $inst 'wdiag.exe'
    $dllInst = Join-Path $inst 'wdiag_hook.dll'
    try {
      $dialogArgs = @('--no-explorer-restart', '--install-root', $inst, '--reg-root', $reg, '--only-name-prefix', $Prefix)
      $cancelled = Invoke-DialogFlow $Exe $dialogArgs @(2)
      $d.cancel_dialog_shown = $cancelled.shown
      $d.cancel_exit = $cancelled.exit
      $d.cancel_installed_nothing = (-not (Test-Path $inst)) -and ($null -eq (Get-RegValue $k.run 'wdiag')) -and (-not (Test-Path $k.uninstall))
      $confirmed = Invoke-DialogFlow $Exe $dialogArgs @(1, 1)
      $d.confirm_dialogs_shown = $confirmed.shown
      $d.install_exit = $confirmed.exit
      $d.exe_copied = (Test-Path $exeInst) -and ((Get-Item $exeInst).Length -eq (Get-Item $Exe).Length)
      $dllHash = if (Test-Path $dllInst) { (Get-FileHash $dllInst).Hash }
      $d.dll_written = [bool]$dllHash -and (@(Get-ChildItem (Join-Path $RepoRoot 'target\release\build\wdiag-*\out\hook-target\release\wdiag_hook.dll') | Where-Object { (Get-FileHash $_.FullName).Hash -eq $dllHash }).Count -gt 0)
      $d.run_value = (Get-RegValue $k.run 'wdiag') -eq "`"$exeInst`""
      $u = [ordered]@{
        name = (Get-RegValue $k.uninstall 'DisplayName') -eq 'wdiag'
        version = (Get-RegValue $k.uninstall 'DisplayVersion') -eq $Version
        icon = (Get-RegValue $k.uninstall 'DisplayIcon') -eq $exeInst
        location = (Get-RegValue $k.uninstall 'InstallLocation') -eq $inst
        uninstall = (Get-RegValue $k.uninstall 'UninstallString') -like "`"$exeInst`" --uninstall*"
        quiet = (Get-RegValue $k.uninstall 'QuietUninstallString') -like "`"$exeInst`" --uninstall --quiet*"
        no_modify = (Get-RegValue $k.uninstall 'NoModify') -eq 1
        no_repair = (Get-RegValue $k.uninstall 'NoRepair') -eq 1
        size = [int](Get-RegValue $k.uninstall 'EstimatedSize') -gt 0
      }
      $d.uninstall_entry = $u
      $d.hook_keys = ((Get-RegValue $k.server '(default)') -eq $dllInst) -and ((Get-RegValue $k.server 'ThreadingModel') -eq 'Apartment') -and ((Get-RegValue $k.handler '(default)') -eq $Clsid)
      $w1 = Wait-Until { $w = @(Get-InstalledWatchers $inst); if ($w.Count -eq 1) { $w } } 8
      $d.watcher_started = [bool]$w1
      $pid1 = if ($w1) { [int]$w1[0].ProcessId } else { 0 }
      $second = Start-Process $exeInst -ArgumentList $watcherArgs -PassThru -WindowStyle Hidden
      $d.second_launch_exited = $second.WaitForExit(8000)
      $d.single_instance = @(Get-InstalledWatchers $inst).Count -eq 1
      $status = (& $Exe '--hook-status' '--install-root' $inst '--reg-root' $reg | Out-String).Trim()
      $d.hook_status = ($LASTEXITCODE -eq 0) -and ($status -eq "installed: $dllInst")
      $d.rerun_exit = Invoke-Exe $Exe $common 30
      $w2 = @(Get-InstalledWatchers $inst)
      $d.rerun_keeps_watcher = ($w2.Count -eq 1) -and ([int]$w2[0].ProcessId -eq $pid1)
      Set-ItemProperty -LiteralPath $k.uninstall -Name DisplayVersion -Value '0.0.1'
      $d.update_exit = Invoke-Exe $Exe $common 40
      $w3 = Wait-Until { $w = @(Get-InstalledWatchers $inst); if ($w.Count -eq 1 -and [int]$w[0].ProcessId -ne $pid1) { $w } } 10
      $d.update_replaced_watcher = [bool]$w3
      $d.update_version_restored = (Get-RegValue $k.uninstall 'DisplayVersion') -eq $Version
      $d.update_dll_kept = (Get-RegValue $k.server '(default)') -eq $dllInst
      $kept = Invoke-DialogFlow $Exe @('--uninstall', '--no-explorer-restart', '--install-root', $inst, '--reg-root', $reg) @(2)
      $d.uninstall_cancel = ($kept.shown -eq 1) -and ($kept.exit -eq 0) -and (Test-Path $exeInst) -and (Test-Path $k.uninstall) -and (@(Get-InstalledWatchers $inst).Count -eq 1)
      $d.uninstall_exit = Invoke-Exe $Exe @('--uninstall', '--quiet', '--no-explorer-restart', '--install-root', $inst, '--reg-root', $reg) 40
      $d.dir_removed = [bool](Wait-Until { -not (Test-Path $inst) } 20 300)
      $d.watcher_gone = @(Get-InstalledWatchers $inst).Count -eq 0
      $gone = [ordered]@{
        uninstall = -not (Test-Path $k.uninstall)
        run = $null -eq (Get-RegValue $k.run 'wdiag')
        clsid = -not (Test-Path $k.clsid)
        handler = -not (Test-Path $k.handler)
      }
      $d.keys_removed = $gone
      $d.runonce_absent = $null -eq (Get-RegValue "HKCU:\$reg\RunOnce" 'wdiag-cleanup')
      $after = Get-RealState
      $d.real_state_unchanged = ((ConvertTo-Json $after -Compress) -eq (ConvertTo-Json $realBefore -Compress))
      $d.pass = ($d.cancel_dialog_shown -eq 1) -and ($d.cancel_exit -eq 0) -and $d.cancel_installed_nothing -and ($d.confirm_dialogs_shown -eq 2) -and ($d.install_exit -eq 0) -and $d.exe_copied -and $d.dll_written -and $d.run_value -and (@($u.Values | Where-Object { -not $_ }).Count -eq 0) -and $d.hook_keys -and $d.watcher_started -and $d.second_launch_exited -and $d.single_instance -and $d.hook_status -and ($d.rerun_exit -eq 0) -and $d.rerun_keeps_watcher -and ($d.update_exit -eq 0) -and $d.update_replaced_watcher -and $d.update_version_restored -and $d.update_dll_kept -and $d.uninstall_cancel -and ($d.uninstall_exit -eq 0) -and $d.dir_removed -and $d.watcher_gone -and (@($gone.Values | Where-Object { -not $_ }).Count -eq 0) -and $d.runonce_absent -and $d.real_state_unchanged
    } finally {
      Stop-InstalledUnder $inst
      Remove-Item -LiteralPath "HKCU:\$reg" -Recurse -Force -ErrorAction SilentlyContinue
      if (Test-Path $inst) { Start-Sleep -Milliseconds 500; Remove-Item -LiteralPath $inst -Recurse -Force -ErrorAction SilentlyContinue }
    }
    $d
  }

  Add-Test 'hook-exact-path' {
    $inst = Join-Path $Root "install-hook-$Stamp"
    $reg = "Software\wdiag-test-hook-$Stamp"
    $name = "$($Prefix)homonym-$Stamp"
    $common = @('--quiet', '--no-explorer-restart', '--install-root', $inst, '--reg-root', $reg, '--only-name-prefix', $Prefix)
    $d = [ordered]@{ pass = $false }
    $fx = $null
    try {
      $d.install_exit = Invoke-Exe $Exe $common 30
      $w = Wait-Until { $x = @(Get-InstalledWatchers $inst); if ($x.Count -eq 1) { $x } } 8
      if (-not $w) { $d.error = 'installed watcher did not start'; return $d }
      $script:savedHook = Get-RealState
      Set-HookKeys (Join-Path $inst 'wdiag_hook.dll')
      $now = Get-Date
      $created = $now.Date.AddHours($now.Hour).AddMinutes($now.Minute - 1).AddSeconds(30)
      $other = New-Fixture $name -Parent 'hom-a' -Created $created
      $s = Open-Scenario $d $name -NoRow -Parent 'hom-b' -Created $created
      if (-not $s) { return $d }
      $fx = $s.fx
      $ours = $s.ours
      $d.locked_path = $fx.dir
      $d.other_path = $other.dir
      $d.shown_path = [W]::CtlText([W]::GetDlgItem($ours.hwnd, 102))
      $d.exact_path = ($d.shown_path -eq $fx.dir)
      $d.not_homonym = ($d.shown_path -ne $other.dir)
      $d.src_path_passed = (@(Get-UiProcess $fx | Where-Object { $_.CommandLine -like '* --src-path *' }).Count -eq 1)
      $d.ui_from_installed_exe = (@(Get-UiProcess $fx | Where-Object { $_.ExecutablePath -ieq (Join-Path $inst 'wdiag.exe') }).Count -eq 1)
      $loaded = @()
      try { $loaded = @((Get-Process -Id $fx.trigger.Id -ErrorAction Stop).Modules | Where-Object { $_.ModuleName -eq 'wdiag_hook.dll' }) } catch { }
      $d.hook_loaded_in_trigger = ($loaded.Count -ge 1)
      $d.hook_module_path = if ($loaded.Count -ge 1) { $loaded[0].FileName } else { $null }
      Click $ours.hwnd 2
      $d.ui_exited = Wait-Gone $ours.pid 10
      $d.tile_gone = [bool](Wait-Until { -not (Get-OrigTile $fx -ForceShow) } 6 300)
      $d.item_kept_in_src = (Test-Path $fx.dir) -and (Test-Path $other.dir)
      $d.pass = $d.exact_path -and $d.not_homonym -and $d.src_path_passed -and $d.ui_from_installed_exe -and $d.hook_loaded_in_trigger -and $d.ui_exited -and $d.tile_gone -and $d.item_kept_in_src
    } finally {
      if ($fx) { Close-Scenario $fx | Out-Null }
      if ($script:savedHook) { Restore-HookKeys $script:savedHook; $script:savedHook = $null }
      Stop-OurUi
      Invoke-Exe $Exe @('--uninstall', '--quiet', '--no-explorer-restart', '--install-root', $inst, '--reg-root', $reg) 40 | Out-Null
      Stop-InstalledUnder $inst
      Remove-Item -LiteralPath "HKCU:\$reg" -Recurse -Force -ErrorAction SilentlyContinue
    }
    $d
  }

  Add-Test 'install-consent' {
    $d = [ordered]@{ pass = $false }
    Ensure-Server
    $e = New-TestEnv 'consent'
    $a = @('--no-explorer-restart') + (Get-EnvArgs $e)
    function Run-ConsentDialog([bool]$toggle) {
      $r = [ordered]@{}
      $p = Start-Process $Exe -ArgumentList (Quote-Args $a) -PassThru
      $null = $p.Handle
      $dlg = Wait-Until { Get-Owned '#32770' $p.Id } 10
      if (-not $dlg) { $r.error = 'confirmation dialog did not appear'; return $r }
      Start-Sleep -Milliseconds 500
      $cb = Get-DialogCheckbox ([IntPtr]$dlg[0])
      $r.checkbox_found = [bool]$cb
      if ($cb) {
        $r.checkbox_text = $cb.Current.Name
        $r.state_default = Get-ToggleState $cb
        if ($toggle) {
          $cb.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
          Start-Sleep -Milliseconds 300
          $r.state_after_toggle = Get-ToggleState $cb
        }
      }
      [W]::PostMessage([IntPtr]$dlg[0], 0x111, [IntPtr]1, [IntPtr]::Zero) | Out-Null
      Wait-Until { -not [W]::IsWindow([IntPtr]$dlg[0]) } 5 | Out-Null
      $done = Wait-Until { Get-Owned '#32770' $p.Id } 10
      if ($done) { Start-Sleep -Milliseconds 300; [W]::PostMessage([IntPtr]$done[0], 0x111, [IntPtr]1, [IntPtr]::Zero) | Out-Null }
      $r.exit = if ($p.WaitForExit(30000)) { $p.ExitCode } else { $null }
      $r
    }
    try {
      $d.unchecked_run = Run-ConsentDialog $false
      $d.network_after_unchecked = Get-TestSetting $e 'Network'
      Remove-TestEnv $e
      $d.checked_run = Run-ConsentDialog $true
      $d.network_after_checked = Get-TestSetting $e 'Network'
      $u = $d.unchecked_run
      $c = $d.checked_run
      $d.pass = $u.checkbox_found -and ($u.state_default -eq 'Off') -and ($u.exit -eq 0) -and ($d.network_after_unchecked -eq 0) -and $c.checkbox_found -and ($c.state_after_toggle -eq 'On') -and ($c.exit -eq 0) -and ($d.network_after_checked -eq 1)
    } finally {
      Remove-TestEnv $e
    }
    $d
  }

  Add-Test 'offline' {
    $d = [ordered]@{ pass = $false }
    Ensure-Server
    $e = New-TestEnv 'off'
    $before = (Get-ServerLines).Count
    $s = $null
    try {
      $t0 = Get-Date
      $d.install_exit = Install-TestEnv $e
      $w = Wait-Until { $x = @(Get-InstalledWatchers $e.inst); if ($x.Count -eq 1) { $x } } 8
      if (-not $w) { $d.error = 'installed watcher did not start'; return $d }
      $wpid = [int]$w[0].ProcessId
      $d.network_setting = Get-TestSetting $e 'Network'
      $s = Open-Scenario $d "$($Prefix)e2e-$Stamp-off"
      if (-not $s) { return $d }
      $ours = $s.ours
      $d.ui_loaded_winhttp = (Get-ModuleNames $ours.pid) -contains 'winhttp.dll'
      $d.original_hidden = (Get-OrigVisible $s.fx) -eq 0
      Click $ours.hwnd 202
      $status = [W]::GetDlgItem($ours.hwnd, 103)
      $d.retry_still_blocked = [bool](Wait-Until { (([W]::CtlText($status)) -match 'bloqu|blocked') -and [W]::IsWindowEnabled([W]::GetDlgItem($ours.hwnd, 202)) } 15 200)
      $row = Wait-Until { Get-Rows $ours | Where-Object { $_.process -match "PID $($s.fx.lock.Id)$" } | Select-Object -First 1 } 10
      if (-not $row) { $d.error = 'lock row missing after retry'; return $d }
      if (-not (Confirm-Terminate $ours $row)) { $d.error = 'confirmation box did not appear'; return $d }
      $d.moved = [bool](Wait-Until { (Test-Path (Join-Path $DstDir $s.fx.name)) -and -not (Test-Path (Join-Path $SrcDir $s.fx.name)) } 10)
      $d.lock_gone = $s.fx.lock.HasExited
      $d.ui_exited = Wait-Gone $ours.pid 12
      $left = 9 - ((Get-Date) - $t0).TotalSeconds
      if ($left -gt 0) { Start-Sleep -Seconds ([math]::Ceiling($left)) }
      $d.server_requests = (Get-ServerLines).Count - $before
      $d.watcher_loaded_winhttp = (Get-ModuleNames $wpid) -contains 'winhttp.dll'
      $d.tcp_connections = @(Get-NetTCPConnection -OwningProcess $wpid -ErrorAction SilentlyContinue).Count
      $d.net_checks_logged = Count-Log $e 'net-check'
      $d.pass = ($d.install_exit -eq 0) -and ($null -eq $d.network_setting) -and (-not $d.ui_loaded_winhttp) -and $d.original_hidden -and $d.retry_still_blocked -and $d.moved -and $d.lock_gone -and $d.ui_exited -and ($d.server_requests -eq 0) -and (-not $d.watcher_loaded_winhttp) -and ($d.tcp_connections -eq 0) -and ($d.net_checks_logged -eq 0)
    } finally {
      if ($s) { Close-Scenario $s.fx | Out-Null }
      Remove-TestEnv $e
    }
    $d
  }

  Add-Test 'translation' {
    $d = [ordered]@{ pass = $false }
    Ensure-Server
    $utf8 = New-Object System.Text.UTF8Encoding $false
    $long = 'x' * 600
    $fr = @"
# fixture
btn.retry = "Recommencer-TEST"
btn.terminate = "Terminer-TEST" # trailing comment
btn.cancel = "$long"
btn.show = "a\u0007b"
btn.close = "Fermer-TEST"
scan.one = "Un seul processus"
scan.many = "%1 seulement"
zzz.unknown = "x"
"@
    $e = New-TestEnv 'lang'
    $remote = $null
    $hang = $null
    try {
      New-Item -ItemType Directory -Force (Join-Path $e.inst 'lang') | Out-Null
      [System.IO.File]::WriteAllText((Join-Path $e.inst 'lang\fr.toml'), $fr, $utf8)
      [System.IO.File]::WriteAllText((Join-Path $e.inst 'lang\de.toml'), "[broken`r`nbtn.retry = 'x'`r`n", $utf8)
      Set-TestSetting $e 'Language' 'fr' 'String'
      $w = Start-TestWatcher $e
      $a = [ordered]@{ pass = $false }
      $s = Open-Scenario $a "$($Prefix)e2e-$Stamp-tr1"
      if (-not $s) { $d.cached = $a; return $d }
      $o = $s.ours
      $a.retry = Get-OurButtonText $o 202
      $a.terminate = Get-OurButtonText $o 201
      $a.close = Get-OurButtonText $o 205
      $a.cancel_too_long_falls_back = (Get-OurButtonText $o 2)
      $a.control_char_falls_back = (Get-OurButtonText $o 204)
      $st = Wait-Until { $t = [W]::CtlText([W]::GetDlgItem($o.hwnd, 103)); if ($t -match 'process') { $t } } 10
      $a.status = $st
      $a.pass = ($a.retry -eq 'Recommencer-TEST') -and ($a.terminate -eq 'Terminer-TEST') -and ($a.cancel_too_long_falls_back -eq 'Cancel') -and ($a.control_char_falls_back -eq 'Show Windows dialog') -and ($st -match '^(1 process holds|\d+ processes hold) this item\.')
      Finish-Scenario $a $s
      $d.cached = $a
      Set-TestSetting $e 'Language' 'de' 'String'
      $b = [ordered]@{ pass = $false }
      $s2 = Open-Scenario $b "$($Prefix)e2e-$Stamp-tr2"
      if (-not $s2) { $d.unparsable = $b; return $d }
      $b.retry = Get-OurButtonText $s2.ours 202
      $b.pass = $b.retry -eq 'Try again'
      Finish-Scenario $b $s2
      $d.unparsable = $b
      Stop-TestWatcher $w

      $remoteDir = Join-Path $script:Srv.dir 'lang'
      [System.IO.File]::WriteAllText((Join-Path $remoteDir 'fr.toml'), "btn.retry = `"Recommencer-NET`"`r`n", $utf8)
      $e2 = New-TestEnv 'langnet'
      $remote = [ordered]@{ pass = $false }
      Set-TestSetting $e2 'Network' 1
      Set-TestSetting $e2 'Language' 'fr' 'String'
      $before = (Get-ServerLines).Count
      $w2 = Start-TestWatcher $e2
      $got = Wait-Until { @(Get-ServerLines | Select-Object -Skip $before | Where-Object { $_ -match '\|GET\|/lang/fr\.toml\|200\|' }).Count -ge 1 } 30
      $remote.first_fetch_200 = [bool]$got
      $cache = Join-Path $e2.inst 'lang\fr.toml'
      $remote.cache_written = [bool](Wait-Until { Test-Path $cache } 5)
      $remote.etag_written = Test-Path (Join-Path $e2.inst 'lang\fr.etag')
      $win2 = Wait-Until { Get-TrayWindow $w2.Id } 5
      $n = Count-Log $e2 'net-done'
      Send-TrayCommand $win2 902
      $remote.second_check_done = [bool](Wait-Until { (Count-Log $e2 'net-done') -gt $n } 20)
      $lines = @(Get-ServerLines | Select-Object -Skip $before)
      $fr304 = @($lines | Where-Object { $_ -match '\|GET\|/lang/fr\.toml\|304\|inm="' })
      $remote.revalidated_304 = $fr304.Count -ge 1
      $remote.user_agent_only = (@($lines | Where-Object { $_ -notmatch "\|ua=wdiag/$([regex]::Escape($Version))\|" }).Count -eq 0)
      $remote.no_identifier_headers = (@($lines | Where-Object { $_ -match 'hdr=.*(Cookie|Authorization|X-)' }).Count -eq 0)
      $remote.headers_seen = (($lines | Select-Object -First 1) -split '\|hdr=')[1]
      $s3 = Open-Scenario $remote "$($Prefix)e2e-$Stamp-tr3"
      if ($s3) {
        $remote.retry_from_cache = Get-OurButtonText $s3.ours 202
        Finish-Scenario $remote $s3
      }
      $remote.pass = $remote.first_fetch_200 -and $remote.cache_written -and $remote.etag_written -and $remote.second_check_done -and $remote.revalidated_304 -and $remote.user_agent_only -and $remote.no_identifier_headers -and ($remote.retry_from_cache -eq 'Recommencer-NET')
      $d.remote_refresh = $remote
      Stop-TestWatcher $w2
      Remove-TestEnv $e2

      $e3 = New-TestEnv 'langhang'
      $hang = [ordered]@{ pass = $false }
      Set-TestSetting $e3 'Network' 1
      Set-TestSetting $e3 'Language' 'fr' 'String'
      Set-ServerMode 'hang'
      $before3 = (Get-ServerLines).Count
      $w3 = Start-TestWatcher $e3
      $parked = Wait-Until { @(Get-ServerLines | Select-Object -Skip $before3 | Where-Object { $_ -match '\|HANG\|' }).Count -ge 1 } 30
      $hang.request_in_flight = [bool]$parked
      $s4 = Open-Scenario $hang "$($Prefix)e2e-$Stamp-tr4"
      if ($s4) {
        $hang.detect_ms_while_hanging = $hang.detect_ms
        $hang.retry_text = Get-OurButtonText $s4.ours 202
        Finish-Scenario $hang $s4
      }
      Set-ServerMode ''
      $hang.pass = $hang.request_in_flight -and [bool]$s4 -and ($hang.detect_ms -le 8000) -and ($hang.retry_text -eq 'Try again')
      $d.hanging_server = $hang
      Stop-TestWatcher $w3
      Remove-TestEnv $e3
      $d.pass = $d.cached.pass -and $d.unparsable.pass -and $remote.pass -and $hang.pass
    } finally {
      Set-ServerMode ''
      Remove-Item (Join-Path $script:Srv.dir 'lang\fr.toml') -Force -ErrorAction SilentlyContinue
      Remove-TestEnv $e
    }
    $d
  }

  Add-Test 'tray' {
    $d = [ordered]@{ pass = $false }
    Ensure-Server
    Ensure-FakeTray
    $utf8 = New-Object System.Text.UTF8Encoding $false
    $dash = [string][char]0x2014
    $e = New-TestEnv 'tray'
    New-Item -ItemType Directory -Force (Join-Path $e.inst 'lang') | Out-Null
    [System.IO.File]::WriteAllText((Join-Path $e.inst 'lang\fr.toml'), "tray.header = `"wdiag %1 $dash actif-TEST`"`r`n", $utf8)
    [System.IO.File]::WriteAllText((Join-Path $e.inst 'lang\de.toml'), "tray.header = `"wdiag %1 $dash aktiv-TEST`"`r`n", $utf8)
    $before = (Get-ServerLines).Count
    $w = Start-TestWatcher $e
    try {
      $win = Wait-Until { Get-TrayWindow $w.Id } 10
      $d.window_found = [bool]$win
      if (-not $win) { return $d }
      $d.window_toplevel_hidden = ($win[2] -eq 0)
      $d.icon_added = Wait-TrayMessages 0 1 10
      $d.icon_add_signature = (@($script:FakeTray.SigSnapshot() | Where-Object { $_ -eq 0x34753423 }).Count -ge 1)
      $d.log_add_ok = (Count-Log $e 'tray-add ok=true') -eq 1
      $baseLang = Get-UiLanguageBase
      $autoExpected = if ($baseLang -eq 'fr') { "wdiag $Version $dash actif-TEST" } elseif ($baseLang -eq 'de') { "wdiag $Version $dash aktiv-TEST" } else { "wdiag $Version $dash active" }
      $m = Open-TrayMenu $win $w.Id
      $d.menu_opened = [bool]$m
      if (-not $m) { return $d }
      $ids = @($m.items | ForEach-Object { [int](($_ -split '\|', 4)[1]) })
      $d.menu_ids = $ids -join ','
      $d.menu_ids_ok = ($d.menu_ids -eq '900,902,-1,903,0,950,951,952,0,953,954')
      $head = Get-MenuEntry $m 900
      $d.header_text = $head.text
      $d.header_ok = ($head.text -eq $autoExpected) -and (($head.state -band 1) -eq 1)
      $check = Get-MenuEntry $m 902
      $net = Get-MenuEntry $m 903
      $d.check_disabled_when_network_off = (($check.state -band 1) -eq 1)
      $d.network_unchecked = (($net.state -band 8) -eq 0)
      $d.no_update_item = -not (Get-MenuEntry $m 901)
      $texts = @($m.items | ForEach-Object { ($_ -split '\|', 4)[3] })
      $d.texts = $texts -join ' / '
      $sub = [W]::GetSubMenu($m.hmenu, 2)
      $subItems = @([W]::MenuItems($sub))
      $d.language_ids = (@($subItems | ForEach-Object { ($_ -split '\|', 4)[1] }) -join ',')
      $d.language_labels = (@($subItems | ForEach-Object { ($_ -split '\|', 4)[3] }) -join ' / ')
      $d.language_ok = ($d.language_ids -eq '910,911,920,921') -and ((([int](($subItems[0] -split '\|', 4)[2])) -band 8) -eq 8)
      Close-TrayMenu $m $w.Id

      Send-TrayCommand $win 911
      $d.lang_en_logged = [bool](Wait-Until { (Count-Log $e 'language=en') -ge 1 } 5)
      $m = Open-TrayMenu $win $w.Id
      $d.header_after_english = (Get-MenuEntry $m 900).text -eq "wdiag $Version $dash active"
      Close-TrayMenu $m $w.Id
      Send-TrayCommand $win 921
      $d.lang_fr_logged = [bool](Wait-Until { (Count-Log $e 'language=fr') -ge 1 } 5)
      $m = Open-TrayMenu $win $w.Id
      $d.header_after_french = (Get-MenuEntry $m 900).text -eq "wdiag $Version $dash actif-TEST"
      Close-TrayMenu $m $w.Id
      $d.language_setting = Get-TestSetting $e 'Language'
      Send-TrayCommand $win 910
      $d.lang_auto_logged = [bool](Wait-Until { (Count-Log $e 'language=auto') -ge 1 } 5)

      $registered = [W]::RegisterMessage('TaskbarCreated')
      [W]::PostMessage([IntPtr]$win[0], $registered, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
      $d.re_registered = Wait-TrayMessages 0 2 10
      $d.log_add_count = Count-Log $e 'tray-add ok=true'

      Send-TrayCommand $win 903
      $d.network_on_logged = [bool](Wait-Until { (Count-Log $e 'network=on') -ge 1 } 5)
      $d.network_setting_on = Get-TestSetting $e 'Network'
      $d.check_ran_after_opt_in = [bool](Wait-Until { (Count-Log $e 'net-done') -ge 1 } 20)
      $m = Open-TrayMenu $win $w.Id
      $d.network_checked_in_menu = ((Get-MenuEntry $m 903).state -band 8) -eq 8
      $d.check_enabled_when_on = (((Get-MenuEntry $m 902).state -band 1) -eq 0)
      Close-TrayMenu $m $w.Id
      Send-TrayCommand $win 903
      $d.network_off_logged = [bool](Wait-Until { (Count-Log $e 'network=off') -ge 1 } 5)
      $d.network_setting_off = Get-TestSetting $e 'Network'

      Send-TrayCommand $win 954
      $d.quit_exits = Wait-Gone $w.Id 10
      $d.icon_deleted = Wait-TrayMessages 2 1 5
      $d.server_only_local = $true
      $d.pass = $d.window_toplevel_hidden -and $d.icon_added -and $d.icon_add_signature -and $d.log_add_ok -and $d.menu_ids_ok -and $d.header_ok -and $d.check_disabled_when_network_off -and $d.network_unchecked -and $d.no_update_item -and $d.language_ok -and $d.lang_en_logged -and $d.header_after_english -and $d.lang_fr_logged -and $d.header_after_french -and ($d.language_setting -eq 'fr') -and $d.lang_auto_logged -and $d.re_registered -and ($d.log_add_count -eq 2) -and $d.network_on_logged -and ($d.network_setting_on -eq 1) -and $d.check_ran_after_opt_in -and $d.network_checked_in_menu -and $d.check_enabled_when_on -and $d.network_off_logged -and ($d.network_setting_off -eq 0) -and $d.quit_exits -and $d.icon_deleted
    } finally {
      Stop-TestWatcher $w
      Remove-TestEnv $e
    }
    $d
  }

  Add-Test 'update' {
    $d = [ordered]@{ pass = $false }
    if (-not (Test-Path $VariantExe)) { $d.error = "variant exe missing: $VariantExe"; return $d }
    if (-not (Get-Minisign)) { $d.error = 'minisign is not installed'; return $d }
    Ensure-Server
    Ensure-FakeTray
    $good = New-TestKey 'good'
    $other = New-TestKey 'other'
    $e = New-TestEnv 'upd'
    Set-TestSetting $e 'Network' 1
    $exeInst = Join-Path $e.inst 'wdiag.exe'
    $verKey = "HKCU:\$($e.reg)\Uninstall\wdiag"
    $variantLen = (Get-Item $VariantExe).Length
    $dash = [string][char]0x2014
    function Invoke-Check($e, $win) {
      $n = Count-Log $e 'net-done'
      Send-TrayCommand $win 902
      [bool](Wait-Until { (Count-Log $e 'net-done') -gt $n } 20)
    }
    function Get-LastAvailable($e) {
      $l = @(Get-LogLines $e | Where-Object { $_ -match '^net-done' }) | Select-Object -Last 1
      if ($l) { ($l -split 'available=')[1] } else { $null }
    }
    function Try-Refusal($name, [string]$expect, $e, $win, [int]$pid0) {
      $r = [ordered]@{ name = $name }
      $n = Count-Log $e "update-refused:$expect"
      Send-TrayCommand $win 901
      $r.refused = [bool](Wait-Until { (Count-Log $e "update-refused:$expect") -gt $n } 20)
      Start-Sleep -Milliseconds 500
      $r.version_unchanged = (Get-RegValue $verKey 'DisplayVersion') -eq $Version
      $r.same_watcher = @(Get-InstalledWatchers $e.inst | Where-Object { [int]$_.ProcessId -eq $pid0 }).Count -eq 1
      $r.nothing_staged = -not (Test-Path (Join-Path $e.inst 'update'))
      $r.pass = $r.refused -and $r.version_unchanged -and $r.same_watcher -and $r.nothing_staged
      $r
    }
    try {
      Set-Latest "v$Version"
      $d.install_exit = Install-TestEnv $e $good.pub
      $w0 = Wait-Until { $x = @(Get-InstalledWatchers $e.inst); if ($x.Count -eq 1) { $x } } 8
      if (-not $w0) { $d.error = 'installed watcher did not start'; return $d }
      $pid0 = [int]$w0[0].ProcessId
      $win = Wait-Until { Get-TrayWindow $pid0 } 10
      if (-not $win) { $d.error = 'tray window missing'; return $d }
      $d.first_check_after_start = [bool](Wait-Until { (Count-Log $e 'net-done') -ge 1 } 30)
      $d.equal_version_not_offered = ((Get-LastAvailable $e) -eq '')
      Set-Latest 'v0.0.5'
      $d.older_check_done = Invoke-Check $e $win
      $d.older_version_not_offered = ((Get-LastAvailable $e) -eq '')
      $m = Open-TrayMenu $win $pid0
      $d.no_update_menu_item_when_not_newer = -not (Get-MenuEntry $m 901)
      Close-TrayMenu $m $pid0

      Publish-Release "v$VariantVersion" $VariantExe $good "wdiag $VariantVersion" -Tamper
      Set-Latest "v$VariantVersion"
      $d.newer_check_done = Invoke-Check $e $win
      $d.newer_offered = ((Get-LastAvailable $e) -eq $VariantVersion)
      $d.badge_logged = [bool](Wait-Until { (Count-Log $e "tray-modify ok=true update=$VariantVersion") -ge 1 } 5)
      $d.badge_sent_to_shell = (@($script:FakeTray.Snapshot() | Where-Object { $_ -eq 1 }).Count -ge 1)
      $m = Open-TrayMenu $win $pid0
      $item = Get-MenuEntry $m 901
      $d.update_item_text = if ($item) { $item.text } else { $null }
      $d.update_item_ok = $item -and (($item.text -eq "Update $VariantVersion available $dash Install") -or ($item.text -eq "Mise $([char]0xE0) jour $VariantVersion disponible $dash Installer") -or ($item.text -like "*$VariantVersion*"))
      Close-TrayMenu $m $pid0

      $refusals = @()
      $refusals += Try-Refusal 'tampered-exe' 'signature' $e $win $pid0
      Publish-Release "v$VariantVersion" $VariantExe $other "wdiag $VariantVersion"
      $refusals += Try-Refusal 'signed-by-another-key' 'signature' $e $win $pid0
      Publish-Release "v$VariantVersion" $VariantExe $good 'wdiag 0.50.0'
      $refusals += Try-Refusal 'trusted-comment-version-differs-from-tag' 'version' $e $win $pid0
      Publish-Release "v$VariantVersion" $Exe $good "wdiag $Version"
      $refusals += Try-Refusal 'replayed-older-signed-release' 'version' $e $win $pid0
      Publish-Release "v$VariantVersion" $VariantExe $good 'timestamp:1 file:wdiag.exe'
      $refusals += Try-Refusal 'trusted-comment-without-version' 'version' $e $win $pid0
      Remove-Item (Join-Path $script:Srv.dir "wewesss\wdiag\releases\download\v$VariantVersion\wdiag.exe.minisig") -Force
      $refusals += Try-Refusal 'signature-file-missing' 'download' $e $win $pid0
      $d.refusals = $refusals
      $d.all_refused = (@($refusals | Where-Object { -not $_.pass }).Count -eq 0)
      $d.nothing_verified_yet = (Count-Log $e 'update-verified') -eq 0

      Publish-Release "v$VariantVersion" $VariantExe $good "wdiag $VariantVersion"
      Send-TrayCommand $win 901
      $d.verified = [bool](Wait-Until { (Count-Log $e 'update-verified') -ge 1 } 30)
      $d.update_started = [bool](Wait-Until { (Count-Log $e 'update-started') -ge 1 } 10)
      $d.installed_new_version = [bool](Wait-Until { (Get-RegValue $verKey 'DisplayVersion') -eq $VariantVersion } 40 300)
      $w1 = Wait-Until { $x = @(Get-InstalledWatchers $e.inst); if ($x.Count -eq 1 -and [int]$x[0].ProcessId -ne $pid0) { $x } } 20
      $d.new_watcher_running = [bool]$w1
      $d.old_watcher_gone = Wait-Gone $pid0 10
      $d.exe_is_new_build = (Test-Path $exeInst) -and ((Get-Item $exeInst).Length -eq $variantLen)
      $assets = @(Get-ServerLines | Where-Object { $_ -match "releases/download/v$([regex]::Escape($VariantVersion))/wdiag\.exe(\.minisig)?\|200\|" })
      $d.assets_downloaded = $assets.Count -ge 2

      $common = @('--quiet', '--no-explorer-restart', '--install-root', $e.inst, '--reg-root', $e.reg)
      $d.guard_equal_exit = Invoke-Exe $VariantExe (@('--update') + $common) 30
      Set-ItemProperty -LiteralPath $verKey -Name DisplayVersion -Value $NewerThanVariant
      $d.guard_newer_installed_exit = Invoke-Exe $VariantExe (@('--update') + $common) 30
      $d.guard_kept_installed_version = (Get-RegValue $verKey 'DisplayVersion') -eq $NewerThanVariant
      Set-ItemProperty -LiteralPath $verKey -Name DisplayVersion -Value $VariantVersion
      $d.guard_downgrade_exit = Invoke-Exe $Exe (@('--update') + $common) 30
      $d.guard_downgrade_kept_exe = (Get-Item $exeInst).Length -eq $variantLen
      Set-ItemProperty -LiteralPath $verKey -Name DisplayVersion -Value '0.5.0'
      $d.guard_upgrade_exit = Invoke-Exe $VariantExe (@('--update') + $common) 40
      $d.guard_upgrade_version = (Get-RegValue $verKey 'DisplayVersion') -eq $VariantVersion
      Invoke-Exe $VariantExe (@('--uninstall') + $common) 40 | Out-Null
      $d.guard_not_installed_exit = Invoke-Exe $VariantExe (@('--update') + $common) 30

      $d.pass = ($d.install_exit -eq 0) -and $d.first_check_after_start -and $d.equal_version_not_offered -and $d.older_check_done -and $d.older_version_not_offered -and $d.no_update_menu_item_when_not_newer -and $d.newer_check_done -and $d.newer_offered -and $d.badge_logged -and $d.badge_sent_to_shell -and $d.update_item_ok -and $d.all_refused -and $d.nothing_verified_yet -and $d.verified -and $d.update_started -and $d.installed_new_version -and $d.new_watcher_running -and $d.old_watcher_gone -and $d.exe_is_new_build -and $d.assets_downloaded -and ($d.guard_equal_exit -eq 1) -and ($d.guard_newer_installed_exit -eq 1) -and $d.guard_kept_installed_version -and ($d.guard_downgrade_exit -eq 1) -and $d.guard_downgrade_kept_exe -and ($d.guard_upgrade_exit -eq 0) -and $d.guard_upgrade_version -and ($d.guard_not_installed_exit -eq 1)
    } finally {
      Remove-TestEnv $e
    }
    $d
  }

  Add-Test 'uninstall-dll-in-use' {
    $d = [ordered]@{ pass = $false }
    $e = New-TestEnv 'dll'
    $k = Get-Keys $e.reg
    $dll = Join-Path $e.inst 'wdiag_hook.dll'
    $exeInst = Join-Path $e.inst 'wdiag.exe'
    $holder = $null
    try {
      $d.install_exit = Install-TestEnv $e
      $d.dll_placed = Test-Path $dll
      $script = Join-Path $Work 'holder.ps1'
      Set-Content -Path $script -Encoding UTF8 -Value @'
param([string]$Dll)
Add-Type -MemberDefinition '[DllImport("kernel32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr LoadLibraryW(string p);' -Name K -Namespace WdiagProbe
[WdiagProbe.K]::LoadLibraryW($Dll) | Out-Null
Start-Sleep 600
'@
      $holder = Start-Tagged "& '$script' -Dll '$dll'" $null
      $d.dll_held = [bool](Wait-Until { (Get-ModuleNames $holder.Id) -contains 'wdiag_hook.dll' } 15)
      $t0 = Get-Date
      $d.uninstall_exit = Invoke-Exe $Exe @('--uninstall', '--quiet', '--no-explorer-restart', '--install-root', $e.inst, '--reg-root', $e.reg) 40
      $d.uninstall_seconds = [math]::Round(((Get-Date) - $t0).TotalSeconds, 1)
      $d.keys_removed = (-not (Test-Path $k.uninstall)) -and ($null -eq (Get-RegValue $k.run 'wdiag')) -and (-not (Test-Path $k.clsid)) -and (-not (Test-Path $k.handler)) -and (-not (Test-Path "HKCU:\$($e.reg)\wdiag"))
      $ro = Get-RegValue "HKCU:\$($e.reg)\RunOnce" 'wdiag-cleanup'
      $d.runonce_command = $ro
      $d.runonce_registered = [bool]$ro -and ($ro -like '*rmdir /s /q*') -and ($ro -like "*$($e.inst)*")
      Start-Sleep -Seconds 6
      $d.dll_left_while_loaded = Test-Path $dll
      $d.exe_removed = -not (Test-Path $exeInst)
      Stop-Tagged $holder.Id
      $d.holder_gone = Wait-Gone $holder.Id 10
      if ($ro) {
        $p = Start-Process cmd.exe -ArgumentList "/c $ro" -WindowStyle Hidden -PassThru
        $null = $p.Handle
        $p.WaitForExit(15000) | Out-Null
      }
      $d.dir_removed_by_runonce_command = [bool](Wait-Until { -not (Test-Path $e.inst) } 10 300)
      $d.pass = ($d.install_exit -eq 0) -and $d.dll_placed -and $d.dll_held -and ($d.uninstall_exit -eq 0) -and $d.keys_removed -and $d.runonce_registered -and $d.dll_left_while_loaded -and $d.exe_removed -and $d.holder_gone -and $d.dir_removed_by_runonce_command
    } finally {
      if ($holder) { Stop-Tagged $holder.Id }
      Remove-TestEnv $e
    }
    $d
  }
}
catch {
  $summary.error = $_.Exception.Message
}
finally {
  foreach ($fx in $Scenarios) {
    try { if (-not $fx.trigger.HasExited) { Close-Scenario $fx | Out-Null } } catch { }
    Stop-Tagged $fx.lock.Id
    Stop-Tagged $fx.trigger.Id
  }
  Stop-OurUi
  foreach ($id in $script:TestWatchers) { Stop-Process -Id $id -Force -ErrorAction SilentlyContinue }
  if ($script:FakeTray) { $script:FakeTray.Stop() }
  Get-ChildItem 'HKCU:\Software' -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -like "wdiag-test-*-$Stamp" } | ForEach-Object { Remove-Item -LiteralPath $_.PSPath -Recurse -Force -ErrorAction SilentlyContinue }
  Get-ChildItem $Root -Directory -ErrorAction SilentlyContinue | Where-Object { $_.Name -like "t-*-$Stamp" -or $_.Name -like "watch-$Stamp" } | ForEach-Object { Remove-Item -LiteralPath $_.FullName -Recurse -Force -ErrorAction SilentlyContinue }
  if ($watcher -and -not $watcher.HasExited) { Stop-Process -Id $watcher.Id -Force -ErrorAction SilentlyContinue }
  foreach ($id in $Started) { Stop-Tagged $id }
  Start-Sleep -Milliseconds 600
  if ($savedHook) { Restore-HookKeys $savedHook }
  if ($clipSaved) {
    if ($null -ne $clipSaved.text) { Use-Clipboard { Set-Clipboard -Value $clipSaved.text } | Out-Null } elseif (-not $clipSaved.any) { [W]::ClipClear() }
    $summary.clipboard_restored = if ($null -ne $clipSaved.text) { 'text' } elseif (-not $clipSaved.any) { 'emptied' } else { 'non-text content was replaced and could not be restored' }
  }
  $summary.windows_closed_explorer = @(Close-ExplorerWindows)
  $left = @(Get-StrayWindows)
  foreach ($w in $left) {
    [W]::PostMessage([IntPtr][int64]$w.hwnd, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  }
  if ($left.Count -gt 0) { Start-Sleep -Milliseconds 800 }
  $summary.windows_found_at_end = @($left)
  $summary.windows_left = @(Get-StrayWindows)
  if ($realBefore) {
    $realAfter = Get-RealState
    $summary.real_state_unchanged = ((ConvertTo-Json $realAfter -Compress) -eq (ConvertTo-Json $realBefore -Compress))
    $summary.hook_keys_restored = ($realAfter.server -eq $realBefore.server) -and ($realAfter.handler -eq $realBefore.handler) -and ($realAfter.clsid_key -eq $realBefore.clsid_key)
  }
  if ($Work.StartsWith($Root) -and (Test-Path $Work)) { Remove-Item -Recurse -Force $Work -ErrorAction SilentlyContinue }
}
$summary.pass = ($summary.tests.Count -eq $expected) -and (@($summary.tests | Where-Object { -not $_.pass }).Count -eq 0) -and ($summary.windows_left.Count -eq 0) -and ($summary.real_state_unchanged -eq $true) -and (-not $summary.error)
$json = $summary | ConvertTo-Json -Depth 6
if ($OutFile) { Set-Content -Path $OutFile -Value $json -Encoding UTF8 } else { $json }
if ($summary.pass) { exit 0 } else { exit 1 }
