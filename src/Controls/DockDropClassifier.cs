using System.IO;

namespace IDock.Controls;

public sealed record DockDropIntents(
    IReadOnlyList<string> PinPaths,
    IReadOnlyList<string> StackFolderPaths,
    int InsertionIndex);

public static class DockDropClassifier
{
    public static DockDropIntents Classify(IEnumerable<string> paths, int insertionIndex)
    {
        var pin = new List<string>();
        var folders = new List<string>();
        foreach (var path in paths.Where(p => !string.IsNullOrWhiteSpace(p)))
        {
            if (Directory.Exists(path)) folders.Add(path);
            else pin.Add(path);
        }
        return new DockDropIntents(pin, folders, Math.Max(0, insertionIndex));
    }
}
