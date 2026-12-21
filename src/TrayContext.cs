using System.Runtime.InteropServices;

namespace IDock;

// The WPF UIAutomationClient wrapper predates ShowContextMenu. Use the
// Windows SDK IUIAutomationElement3 ABI only for explicit context requests.
// All interface pointers live on one COM worker call and are released there.
internal static class TrayContext
{
    private delegate int FromHandle(nint client,nint hwnd,out nint result);
    private delegate int GetObject(nint self,out nint result);
    private delegate int FindAll(nint element,int scope,nint condition,out nint array);
    private delegate int Count(nint array,out int count);
    private delegate int ElementAt(nint array,int index,out nint element);
    private delegate int RuntimeId(nint element,[MarshalAs(UnmanagedType.SafeArray,SafeArraySubType=VarEnum.VT_I4)] out int[] id);
    private delegate int Show(nint element);
    private static T Method<T>(nint instance,int slot) where T:Delegate =>
        Marshal.GetDelegateForFunctionPointer<T>(Marshal.ReadIntPtr(Marshal.ReadIntPtr(instance),slot*IntPtr.Size));

    internal static bool Open(nint bridge,int[] expected)
    {
        var clientId=new Guid("30CBE57D-D9D0-452A-AB13-7AC5AC4825EE");
        var elementId=new Guid("8471DF34-AEE0-4A01-A7DE-7DB9AF12C296");
        object? automation=null;
        nint unknown=0,client=0,root=0,condition=0,all=0;
        try
        {
            automation=Activator.CreateInstance(Type.GetTypeFromCLSID(new("E22AD333-B25F-460C-83D0-0581107395C9"),true)!)!;
            unknown=Marshal.GetIUnknownForObject(automation);
            if (Marshal.QueryInterface(unknown,ref clientId,out client)!=0 ||
                Method<FromHandle>(client,6)(client,bridge,out root)!=0 || root==0 ||
                Method<GetObject>(client,21)(client,out condition)!=0 || condition==0 ||
                Method<FindAll>(root,6)(root,4,condition,out all)!=0 || all==0 ||
                Method<Count>(all,3)(all,out int count)!=0) return false;
            for(int i=0;i<count;i++)
            {
                if (Method<ElementAt>(all,4)(all,i,out nint item)!=0 || item==0) continue;
                nint extended=0;
                try
                {
                    if (Method<RuntimeId>(item,4)(item,out var id)!=0 || !expected.AsSpan().SequenceEqual(id)) continue;
                    return Marshal.QueryInterface(item,ref elementId,out extended)==0 && Method<Show>(extended,91)(extended)==0;
                }
                finally
                {
                    if (extended!=0) Marshal.Release(extended);
                    Marshal.Release(item);
                }
            }
            return false;
        }
        catch (Exception ex) when (ex is COMException or InvalidCastException or UnauthorizedAccessException or NotSupportedException)
        { return false; }
        finally
        {
            foreach(var ptr in new[]{ all,condition,root,client,unknown }) if (ptr!=0) Marshal.Release(ptr);
            if (automation!=null) Marshal.ReleaseComObject(automation);
        }
    }
}
