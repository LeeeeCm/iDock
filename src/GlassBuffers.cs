using System.Runtime.InteropServices;

namespace IDock;

// A channel owns one block for its last capture (also used as blur scratch)
// and one output image. Release both as soon as the channel retires, without
// waiting for large-object collections. A lease never crosses an await.
internal sealed unsafe class GlassBuffers : SafeBuffer
{
    private readonly int count, split;
    internal int CaptureCount => split;
    internal int OutputCount => count-split;
    private static long bytesInUse;
    internal static long BytesInUse=>Interlocked.Read(ref bytesInUse);

    internal GlassBuffers(int capture,int output) : base(true)
    {
        if (capture<output || output<=0) throw new ArgumentOutOfRangeException(nameof(output));
        count=checked(capture+output);
        split=capture;
        int bytes=checked(count*sizeof(int));
        SetHandle((nint)NativeMemory.Alloc((nuint)bytes));
        Initialize((ulong)bytes);
        Interlocked.Add(ref bytesInUse,bytes);
    }

    protected override bool ReleaseHandle()
    {
        NativeMemory.Free((void*)handle);
        Interlocked.Add(ref bytesInUse,-(long)count*sizeof(int));
        return true;
    }

    internal Lease Borrow()=>new(this);
    internal readonly ref struct Lease
    {
        private readonly GlassBuffers owner;
        internal readonly Span<int> Previous, Pixels;
        internal Lease(GlassBuffers owner)
        {
            this.owner=owner;
            byte* address=null;
            owner.AcquirePointer(ref address);
            var block=new Span<int>(address,owner.count);
            Previous=block[..owner.split];
            Pixels=block[owner.split..];
        }
        public void Dispose()=>owner.ReleasePointer();
    }
}
