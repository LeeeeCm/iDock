namespace IDock.Controls;

public sealed record DockDragUpdate(int TargetIndex, bool IsOutside, bool UnpinArmed, bool UnpinCancelled);

public sealed record DockDragCompletion(
    string ItemId,
    int StartIndex,
    int TargetIndex,
    bool RequestsReorder,
    bool RequestsUnpin);

public sealed class DockDragTracker
{
    public const double UnpinDistanceDips = 48;
    public static readonly TimeSpan UnpinDwell = TimeSpan.FromMilliseconds(200);

    private readonly List<double> slotCenters = new();
    private string itemId = string.Empty;
    private int startIndex;
    private int targetIndex;
    private bool active;
    private bool unpinArmed;
    private bool everArmed;
    private bool unpinCancelled;
    private TimeSpan? outsideSince;

    public bool IsActive => active;

    public void BeginItemDrag(string id, int sourceIndex, IReadOnlyList<double> itemCenters)
    {
        if (string.IsNullOrWhiteSpace(id)) throw new ArgumentException("item id is required", nameof(id));
        if (sourceIndex < 0 || sourceIndex >= itemCenters.Count) throw new ArgumentOutOfRangeException(nameof(sourceIndex));

        itemId = id;
        startIndex = sourceIndex;
        targetIndex = sourceIndex;
        slotCenters.Clear();
        for (var i = 0; i < itemCenters.Count; i++)
            if (i != sourceIndex) slotCenters.Add(itemCenters[i]);
        active = true;
        unpinArmed = false;
        everArmed = false;
        unpinCancelled = false;
        outsideSince = null;
    }

    public DockDragUpdate Update(double pointerX, double outsideDistance, TimeSpan now)
    {
        EnsureActive();
        targetIndex = slotCenters.Count(center => center < pointerX);

        bool outside = outsideDistance > UnpinDistanceDips;
        if (outside)
        {
            outsideSince ??= now;
            unpinArmed = now - outsideSince.Value > UnpinDwell;
            if (unpinArmed) everArmed = true;
            unpinCancelled = false;
        }
        else
        {
            outsideSince = null;
            unpinArmed = false;
            if (everArmed) unpinCancelled = true;
        }

        return new DockDragUpdate(targetIndex, outside, unpinArmed, unpinCancelled);
    }

    public DockDragCompletion Complete()
    {
        EnsureActive();
        bool unpin = unpinArmed;
        var result = new DockDragCompletion(
            itemId,
            startIndex,
            targetIndex,
            !unpin && targetIndex != startIndex,
            unpin);
        Reset();
        return result;
    }

    public void Cancel() => Reset();

    private void EnsureActive()
    {
        if (!active) throw new InvalidOperationException("No active dock item drag.");
    }

    private void Reset()
    {
        active = false;
        unpinArmed = false;
        everArmed = false;
        unpinCancelled = false;
        outsideSince = null;
        slotCenters.Clear();
    }
}
