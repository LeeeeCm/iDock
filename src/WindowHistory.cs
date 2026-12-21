namespace IDock;

// Dock order stays stable while switching order follows focus. Do not
// inherit history when another process reuses a window handle.
internal sealed class WindowHistory
{
    private WindowItem[] ordered=[];
    internal WindowItem[] Entries => ordered;
    internal void Observe(IEnumerable<WindowItem> entries,nint foreground,nint[] zOrder)
    {
        var current=entries.DistinctBy(i=>i.Window.Handle).ToDictionary(i=>i.Window.Handle);
        var next=new List<WindowItem>(current.Count);
        void Take(nint handle)
        {
            if(current.Remove(handle,out var item)) next.Add(item);
        }
        Take(foreground);
        foreach(var previous in ordered)
            if(current.TryGetValue(previous.Window.Handle,out var item) && previous.Same(item))
                Take(previous.Window.Handle);
        foreach(var handle in zOrder) Take(handle);
        next.AddRange(current.Values);
        ordered=next.ToArray();
    }

    internal void Touch(nint handle)
    {
        int index=Array.FindIndex(ordered,i=>i.Window.Handle==handle);
        if (index<=0) return;
        var first=ordered[index];
        Array.Copy(ordered,0,ordered,1,index);
        ordered[0]=first;
    }

    internal WindowItem[][] Groups(nint monitor=0) => ordered
        .Where(i=>monitor==0 || i.Window.Monitor==monitor)
        .GroupBy(i=>i.Group,StringComparer.OrdinalIgnoreCase).Select(g=>g.ToArray()).ToArray();
}

internal sealed class AppCycle
{
    internal readonly WindowItem[][] Groups;
    internal int AppIndex { get; private set; }
    internal int WindowIndex { get; private set; }
    internal WindowItem[] Current => Groups[AppIndex];
    internal WindowItem Selected => Current[WindowIndex];

    internal AppCycle(WindowItem[][] groups,nint foreground,bool reverse)
    {
        Groups=groups;
        if (groups[0][0].Window.Handle==foreground || reverse) Step(reverse ? -1 : 1);
    }

    internal void Step(int delta)
    {
        if (Groups.Length==1) MoveWindow(delta);
        else Pick((AppIndex+delta+Groups.Length)%Groups.Length);
    }
    internal void MoveWindow(int delta) => WindowIndex=(WindowIndex+delta+Current.Length)%Current.Length;
    internal void Pick(int index) { AppIndex=index; WindowIndex=0; }
    internal void Choose(int index) => WindowIndex=index;
}
