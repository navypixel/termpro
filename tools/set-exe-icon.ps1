# Replaces the icon inside a built .exe with the icons in an .ico file.
#   powershell -ExecutionPolicy Bypass -File tools\set-exe-icon.ps1 <exe> <ico>
# Tauri links the same icon (icons\icon.ico) into every exe of the package,
# so build.bat runs this on TermPro-Diagnostics.exe to give it its own icon.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Ico)
$ErrorActionPreference = "Stop"

Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;

public static class ExeIcon {
    const int RT_ICON = 3, RT_GROUP_ICON = 14;
    const uint LOAD_LIBRARY_AS_DATAFILE = 2;

    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern IntPtr LoadLibraryEx(string f, IntPtr h, uint flags);
    [DllImport("kernel32")] static extern bool FreeLibrary(IntPtr h);
    delegate bool EnumNameProc(IntPtr m, IntPtr type, IntPtr name, IntPtr p);
    delegate bool EnumLangProc(IntPtr m, IntPtr type, IntPtr name, ushort lang, IntPtr p);
    [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern bool EnumResourceNames(IntPtr m, IntPtr type, EnumNameProc cb, IntPtr p);
    [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern bool EnumResourceLanguages(IntPtr m, IntPtr type, IntPtr name, EnumLangProc cb, IntPtr p);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern IntPtr BeginUpdateResource(string f, bool deleteAll);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool UpdateResource(IntPtr h, IntPtr type, IntPtr name, ushort lang, byte[] data, uint size);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool UpdateResource(IntPtr h, IntPtr type, string name, ushort lang, byte[] data, uint size);
    [DllImport("kernel32", SetLastError = true)] static extern bool EndUpdateResource(IntPtr h, bool discard);

    class Res { public IntPtr Id; public string Name; public ushort Lang; }

    static List<Res> List(IntPtr m, int type) {
        var list = new List<Res>();
        EnumResourceNames(m, (IntPtr)type, (mm, t, n, p) => {
            bool isInt = ((long)n >> 16) == 0;
            string name = isInt ? null : Marshal.PtrToStringUni(n);
            IntPtr id = isInt ? n : IntPtr.Zero;
            EnumResourceLanguages(mm, t, n, (m2, t2, n2, lang, p2) => {
                list.Add(new Res { Id = id, Name = name, Lang = lang }); return true; }, IntPtr.Zero);
            return true;
        }, IntPtr.Zero);
        return list;
    }

    public static string Apply(string exe, string ico) {
        // read the .ico: ICONDIR + ICONDIRENTRY[] + image data
        byte[] f = File.ReadAllBytes(ico);
        int count = BitConverter.ToUInt16(f, 4);
        var images = new List<byte[]>();
        var group = new MemoryStream();
        var gw = new BinaryWriter(group);
        gw.Write((ushort)0); gw.Write((ushort)1); gw.Write((ushort)count);
        for (int i = 0; i < count; i++) {
            int e = 6 + 16 * i;
            int size = BitConverter.ToInt32(f, e + 8), off = BitConverter.ToInt32(f, e + 12);
            byte[] img = new byte[size]; Array.Copy(f, off, img, 0, size); images.Add(img);
            gw.Write(f, e, 12);              // width..bytesInRes (12 bytes, same layout)
            gw.Write((ushort)(i + 1));       // GRPICONDIRENTRY: resource id instead of file offset
        }
        gw.Flush();

        // find the existing icon resources and the group's name / language
        IntPtr m = LoadLibraryEx(exe, IntPtr.Zero, LOAD_LIBRARY_AS_DATAFILE);
        if (m == IntPtr.Zero) throw new Exception("cannot open " + exe);
        List<Res> icons, groups;
        try { icons = List(m, RT_ICON); groups = List(m, RT_GROUP_ICON); } finally { FreeLibrary(m); }
        if (groups.Count == 0) throw new Exception("the exe has no icon to replace");
        Res g = groups[0];

        IntPtr h = BeginUpdateResource(exe, false);
        if (h == IntPtr.Zero) throw new Exception("BeginUpdateResource failed: " + Marshal.GetLastWin32Error());
        bool ok = true;
        foreach (var r in icons) ok &= UpdateResource(h, (IntPtr)RT_ICON, r.Id, r.Lang, null, 0);
        foreach (var r in groups) ok &= r.Name != null
            ? UpdateResource(h, (IntPtr)RT_GROUP_ICON, r.Name, r.Lang, null, 0)
            : UpdateResource(h, (IntPtr)RT_GROUP_ICON, r.Id, r.Lang, null, 0);
        for (int i = 0; i < images.Count; i++)
            ok &= UpdateResource(h, (IntPtr)RT_ICON, (IntPtr)(i + 1), g.Lang, images[i], (uint)images[i].Length);
        byte[] gd = group.ToArray();
        ok &= g.Name != null
            ? UpdateResource(h, (IntPtr)RT_GROUP_ICON, g.Name, g.Lang, gd, (uint)gd.Length)
            : UpdateResource(h, (IntPtr)RT_GROUP_ICON, g.Id, g.Lang, gd, (uint)gd.Length);
        if (!ok) { EndUpdateResource(h, true); throw new Exception("UpdateResource failed: " + Marshal.GetLastWin32Error()); }
        if (!EndUpdateResource(h, false)) throw new Exception("EndUpdateResource failed: " + Marshal.GetLastWin32Error());
        return string.Format("replaced {0} icon images, group {1}", images.Count, g.Name ?? ((long)g.Id).ToString());
    }
}
"@

[ExeIcon]::Apply((Resolve-Path $Exe).Path, (Resolve-Path $Ico).Path)
