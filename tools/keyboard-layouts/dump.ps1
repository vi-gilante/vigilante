Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class K {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr LoadKeyboardLayoutW(string klid, uint flags);
  [DllImport("user32.dll")] public static extern uint MapVirtualKeyExW(uint code, uint type, IntPtr hkl);
  [DllImport("user32.dll")] public static extern int ToUnicodeEx(uint vk, uint sc, byte[] state, StringBuilder buf, int n, uint flags, IntPtr hkl);
}
'@
$layouts = [ordered]@{
 'us'='00000409'; 'fr'='0000040C'; 'be'='0000080C'; 'de'='00000407'; 'ch'='00000807'; 'chfr'='0000100C';
 'es'='0000040A'; 'it'='00000410'; 'pt'='00000816'; 'ptbr'='00000416'; 'uk'='00000809'; 'sv'='0000041D'; 'fi'='0000040B';
 'da'='00000406'; 'no'='00000414'; 'usi'='00020409' }
$lines = @()
foreach ($name in $layouts.Keys) {
  $h = [K]::LoadKeyboardLayoutW($layouts[$name], 0x80)
  if ($h -eq [IntPtr]::Zero) { $lines += "$name FAILED"; continue }
  foreach ($sc in (0x02..0x35) + 0x56) {
    $vk = [K]::MapVirtualKeyExW($sc, 3, $h)   # MAPVK_VSC_TO_VK_EX
    $buf = New-Object System.Text.StringBuilder 8
    $st = New-Object byte[] 256
    $r = [K]::ToUnicodeEx($vk, $sc, $st, $buf, 8, 0, $h)
    $ch = if ($r -eq 1) { [int][char]$buf.ToString()[0] } elseif ($r -lt 0) { -1 } else { 0 }
    # clear dead-key state
    if ($r -lt 0) { [void][K]::ToUnicodeEx($vk, $sc, $st, $buf, 8, 0, $h) }
    $lines += ("{0} {1:X2} {2:X2} {3}" -f $name, $sc, $vk, $ch)
  }
}
$lines | Set-Content -Encoding ascii "$PSScriptRoot\dump.txt"
$lines.Count
