using System.Windows;

namespace IDock;

// Share the immutable templates on this dispatcher. Window-specific colors
// and the glass scene remain dynamic resources on their individual owners.
public sealed class DockResources : ResourceDictionary
{
    [ThreadStatic] private static ResourceDictionary? art;

    public DockResources()
    {
        MergedDictionaries.Add(art ??= new ResourceDictionary
        {
            Source = new Uri("/iDock;component/DockArt.xaml", UriKind.Relative)
        });
    }
}
