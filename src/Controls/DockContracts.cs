namespace IDock.Controls;

public enum DockItemKind
{
    Application,
    File,
    Folder,
    Stack
}

public sealed record DockItemState(string Id, string DisplayName, DockItemKind Kind, bool IsPinned,
    System.Windows.Media.ImageSource? Icon = null, bool Running = false, bool Active = false);

public enum DockIntentSource
{
    Pointer,
    Keyboard,
    Drop
}

public enum DockKeyAction
{
    FocusPrevious,
    FocusNext,
    ReorderBackward,
    ReorderForward,
    Unpin,
    Cancel
}

public sealed class DockPinIntentEventArgs : EventArgs
{
    public DockPinIntentEventArgs(IEnumerable<string> paths, int insertionIndex, DockIntentSource source)
    {
        Paths = paths.ToArray();
        InsertionIndex = insertionIndex;
        Source = source;
    }

    public IReadOnlyList<string> Paths { get; }
    public int InsertionIndex { get; }
    public DockIntentSource Source { get; }
}

public sealed class DockStackIntentEventArgs : EventArgs
{
    public DockStackIntentEventArgs(string folderPath, int insertionIndex, DockIntentSource source)
    {
        FolderPath = folderPath;
        InsertionIndex = insertionIndex;
        Source = source;
    }

    public string FolderPath { get; }
    public int InsertionIndex { get; }
    public DockIntentSource Source { get; }
}

public sealed class DockReorderIntentEventArgs : EventArgs
{
    public DockReorderIntentEventArgs(string itemId, int sourceIndex, int targetIndex, DockIntentSource source)
    {
        ItemId = itemId;
        SourceIndex = sourceIndex;
        TargetIndex = targetIndex;
        Source = source;
    }

    public string ItemId { get; }
    public int SourceIndex { get; }
    public int TargetIndex { get; }
    public DockIntentSource Source { get; }
}

public sealed class DockUnpinIntentEventArgs : EventArgs
{
    public DockUnpinIntentEventArgs(string itemId, DockIntentSource source)
    {
        ItemId = itemId;
        Source = source;
    }

    public string ItemId { get; }
    public DockIntentSource Source { get; }
}

public sealed class DockInteractionCancelledEventArgs : EventArgs
{
    public DockInteractionCancelledEventArgs(string interaction)
    {
        Interaction = interaction;
    }

    public string Interaction { get; }
}
