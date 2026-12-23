# Open a document, capture the app's window once it has drawn, and let the app quit by itself.
# Copied from duchuynguyen93/timbre (MIT) and cut down. Keep this file ASCII: PowerShell 5.1
# reads it in the system code page.
param(
    [string]$Exe,
    [string]$File,
    [string]$OutDir = "shots"
)
$ErrorActionPreference = "Stop"

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @"
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;

public static class Shot {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();

    // Physical pixels, so the picture is not cut off on a scaled display.
    public static void InitDpi() { SetProcessDPIAware(); }

    // The process's visible window whose title names the file (not its console).
    public static IntPtr FindWindow(uint pid, string title) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p != pid || !IsWindowVisible(h)) return true;
            var sb = new StringBuilder(512);
            GetWindowText(h, sb, 512);
            if (!sb.ToString().Contains(title)) return true;
            found = h;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    public static void Capture(IntPtr h, string path) {
        ShowWindow(h, 9); // SW_RESTORE
        SetForegroundWindow(h);
        System.Threading.Thread.Sleep(1000);
        RECT r; GetWindowRect(h, out r);
        int w = r.Right - r.Left, ht = r.Bottom - r.Top;
        using (var bmp = new Bitmap(w, ht, PixelFormat.Format32bppArgb))
        using (var g = Graphics.FromImage(bmp)) {
            g.CopyFromScreen(r.Left, r.Top, 0, 0, new Size(w, ht), CopyPixelOperation.SourceCopy);
            bmp.Save(path, ImageFormat.Png);
        }
    }
}
"@

[Shot]::InitDpi()
New-Item -ItemType Directory -Force $OutDir | Out-Null
$out = (Resolve-Path $OutDir).Path
$exePath = (Resolve-Path $Exe).Path
$log = Join-Path $out "app.log"

$proc = Start-Process -FilePath $exePath -ArgumentList "--quit-after", "15", "`"$File`"" -PassThru -RedirectStandardError $log
$null = $proc.Handle # keep the handle so ExitCode is not empty
try {
    $hwnd = [IntPtr]::Zero
    $deadline = (Get-Date).AddSeconds(30)
    while ((Get-Date) -lt $deadline -and -not $proc.HasExited) {
        $hwnd = [Shot]::FindWindow([uint32]$proc.Id, (Split-Path $File -Leaf))
        if ($hwnd -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 300
    }
    if ($hwnd -eq [IntPtr]::Zero) {
        Get-Content $log -Encoding UTF8
        throw "no window (exited: $($proc.HasExited))"
    }
    Start-Sleep -Seconds 8
    [Shot]::Capture($hwnd, (Join-Path $out "window.png"))
    if (-not $proc.WaitForExit(60000)) { throw "the app did not quit by itself" }
    if ($proc.ExitCode -ne 0) {
        Get-Content $log -Encoding UTF8
        throw "exit code $($proc.ExitCode)"
    }
}
finally {
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
}
