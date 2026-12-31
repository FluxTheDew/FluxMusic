$ErrorActionPreference = 'Continue'
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type -ReferencedAssemblies System.Drawing @'
using System; using System.Drawing; using System.Drawing.Imaging; using System.Runtime.InteropServices; using System.Text;
public static class W {
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern uint PrivateExtractIcons(string f,int i,int cx,int cy,IntPtr[] h,uint[] id,uint n,uint fl);
 [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
 [DllImport("user32.dll")] public static extern IntPtr GetClassLongPtr(IntPtr h,int i);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] public static extern void mouse_event(uint f,int x,int y,uint d,IntPtr e);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out R r);
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
 [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h,int c);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
 [DllImport("user32.dll",EntryPoint="mouse_event")] static extern void me(uint f,int x,int y,int d,IntPtr e);
 public static void Wheel(int d){ me(0x800,0,0,d,IntPtr.Zero); }
 public struct R { public int L,T,Rt,B; }
 [StructLayout(LayoutKind.Sequential)] public struct SZ { public int cx,cy; }
 [ComImport,Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
 public interface IShellItemImageFactory { [PreserveSig] int GetImage(SZ s,int f,out IntPtr h); }
 [DllImport("shell32.dll",CharSet=CharSet.Unicode,PreserveSig=false)] public static extern void SHCreateItemFromParsingName(string p,IntPtr b,[MarshalAs(UnmanagedType.LPStruct)] Guid g,out IShellItemImageFactory o);
 public static string Shell(string p,int s,string outp){ IShellItemImageFactory f; SHCreateItemFromParsingName(p,IntPtr.Zero,typeof(IShellItemImageFactory).GUID,out f); IntPtr h; int r=f.GetImage(new SZ{cx=s,cy=s},4,out h); if(r!=0) return "HR "+r.ToString("x"); using(var b=Image.FromHbitmap(h)) b.Save(outp,ImageFormat.Png); return "ok"; }
 public static string Extract(string p,int s,string outp){ var h=new IntPtr[1]; var id=new uint[1]; uint n=PrivateExtractIcons(p,0,s,s,h,id,1,0); if(h[0]==IntPtr.Zero) return "n="+n+" NULL"; using(var i=Icon.FromHandle(h[0])) using(var b=i.ToBitmap()) b.Save(outp,ImageFormat.Png); return "ok"; }
}
'@
[W]::SetProcessDPIAware() | Out-Null
$shots = "$env:RUNNER_TEMP\shots"; New-Item -ItemType Directory -Force $shots | Out-Null
function Shot($name) { $b=[Windows.Forms.Screen]::PrimaryScreen.Bounds; $bmp=New-Object Drawing.Bitmap $b.Width,$b.Height; $g=[Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen(0,0,0,0,$bmp.Size); $bmp.Save("$shots\$name.png"); $g.Dispose(); $bmp.Dispose() }
function Dump { foreach($f in Get-ChildItem $shots -Filter *.png){ $s=[Convert]::ToBase64String([IO.File]::ReadAllBytes($f.FullName)); "@@FILE $($f.Name)"; for($i=0;$i -lt $s.Length;$i+=4000){ '@@' + $s.Substring($i,[Math]::Min(4000,$s.Length-$i)) }; '@@END' } }
