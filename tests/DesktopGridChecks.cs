using System.Runtime.InteropServices;
using Accessibility;
using IDock;

internal static class DesktopGridChecks
{
    [DllImport("user32", CharSet=CharSet.Unicode)]
    private static extern nint FindWindowEx(nint parent,nint after,string? name,string? title);
    [DllImport("user32")] private static extern nint GetShellWindow();
    [DllImport("user32")] private static extern bool IsWindowVisible(nint hwnd);
    [DllImport("oleacc")] private static extern int AccessibleObjectFromWindow(nint hwnd,uint id,ref Guid iid,
        [MarshalAs(UnmanagedType.Interface)] out IAccessible view);
    [DllImport("oleacc")] private static extern int AccessibleChildren(IAccessible parent,int start,int count,
        [Out, MarshalAs(UnmanagedType.LPArray,SizeParamIndex=2)] object[] children,out int read);

    // MSAA exposes the rectangles even when the desktop UIA provider has no children.
    // Never select, rename or manually place the user's desktop items.
    internal static PixelRect[] Read()
    {
        WindowTarget.GetWindowThreadProcessId(GetShellWindow(),out int shell);
        for (nint h=FindWindowEx(0,0,null,null); h!=0; h=FindWindowEx(0,h,null,null))
        {
            if (WindowTarget.GetWindowThreadProcessId(h,out int pid)==0 || pid!=shell) continue;
            var view=FindWindowEx(h,0,"SHELLDLL_DefView",null);
            if (view==0) continue;
            var list=FindWindowEx(view,0,"SysListView32","FolderView");
            if (list==0 || !IsWindowVisible(list)) continue;
            var iid=typeof(IAccessible).GUID;
            Marshal.ThrowExceptionForHR(AccessibleObjectFromWindow(list,0xfffffffc,ref iid,out var root));
            try
            {
                var children=new object[root.accChildCount];
                if (children.Length==0) return [];
                Marshal.ThrowExceptionForHR(AccessibleChildren(root,0,children.Length,children,out int count));
                var boxes=new List<PixelRect>();
                for (int i=0;i<count;i++)
                {
                    var child=children[i] as IAccessible;
                    try
                    {
                        (child??root).accLocation(out int x,out int y,out int w,out int hgt,child==null?children[i]:0);
                        if (w>0 && hgt>0) boxes.Add(new(x,y,x+w,y+hgt));
                    }
                    finally { if (child!=null) Marshal.ReleaseComObject(child); }
                }
                return boxes.OrderBy(b=>b.Left).ThenBy(b=>b.Top).ToArray();
            }
            finally { Marshal.ReleaseComObject(root); }
        }
        return [];
    }

    internal static void Check(Display[] screens,PixelRect[] before,bool enabled)
    {
        if (before.Length==0) { Console.WriteLine("SKIP no visible desktop icons"); return; }
        var current=Read();
        if (current.Length!=before.Length) throw new Exception("Desktop contents changed during test");
        foreach (var screen in screens)
        {
            var icons=current.Where(b=>screen.Bounds.Covers(b)).ToArray();
            if (icons.Length==0) continue;
            int first=icons.Min(b=>b.Top);
            Console.WriteLine($"desktop icons={icons.Length} first={first} workTop={screen.Work.Top}");
            if (first<screen.Work.Top) throw new Exception("Desktop icons under the menu");
        }
        if (!enabled && !current.Select(b=>(b.Left,b.Top)).SequenceEqual(before.Select(b=>(b.Left,b.Top))))
            throw new Exception("Desktop grid did not restore");
        Console.WriteLine("PASS desktop icon positions");
    }
}
