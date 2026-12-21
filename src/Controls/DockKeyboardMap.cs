using System.Windows.Input;

namespace IDock.Controls;

public static class DockKeyboardMap
{
    public static bool TryMap(Key key, ModifierKeys modifiers, out DockKeyAction action)
    {
        action = default;
        bool plain = modifiers == ModifierKeys.None;
        bool controlOnly = modifiers == ModifierKeys.Control;

        if (key == Key.Escape && plain) action = DockKeyAction.Cancel;
        else if (key == Key.Left && plain) action = DockKeyAction.FocusPrevious;
        else if (key == Key.Right && plain) action = DockKeyAction.FocusNext;
        else if (key == Key.Left && controlOnly) action = DockKeyAction.ReorderBackward;
        else if (key == Key.Right && controlOnly) action = DockKeyAction.ReorderForward;
        else if (key == Key.Delete && plain) action = DockKeyAction.Unpin;
        else return false;
        return true;
    }
}
